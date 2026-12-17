"""Installed Replay on a public Watch stream. All events share one clock tick."""
import asyncio
import json


async def exercise_replay(app, ws, runs, connect):
    at = 1797500100000
    steps = [dict(id=name, host="linux-01", attempts=[]) for name in
             ("Implement fix", "Run tests", "Codex", "Claude Code", "Evaluate reviews")]
    definition = [dict(id=s["id"]) for s in steps]
    definition[0]["next"] = [{"to": "Run tests"}]
    definition[1]["next"] = [{"to": "Codex"}, {"to": "Claude Code"}]
    for s in definition[2:4]:
        s["next"] = [{"to": "Evaluate reviews"}]
    steps[1]["attempts"] = [
        dict(number=1, iteration=i, status=status, startedAt=at, finishedAt=at)
        for i, status in enumerate(["failed", "succeeded"], 1)]
    for s in steps[2:4]:
        s["attempts"] = [dict(number=1, status="running", startedAt=at, reason="Future work")]
    run = dict(id=188, project="Relay", title="Duplicate export regression", workflow="Issue to PR",
               coordinator="linux-01", startedAt=at, status="running", steps=steps,
               snapshot=dict(definition=dict(name="Issue to PR", steps=definition)))
    runs.append(run)
    events = []

    def record(index, kind, **fields):
        events.append(dict(seq=49 + len(events), at=at, runId=188, stepId=steps[index]["id"],
                           attempt=1, kind=kind) | fields)

    record(0, "stepSucceeded")
    record(1, "stepStarted")
    record(1, "command", stderr="FAIL tests/export.test.ts:42\nExpected jobs.length to be 1\nReceived 2",
           exitCode=1)
    record(1, "routed", to="Implement fix", reason="Exit code 1 routes back to Implement fix")
    record(0, "stepSucceeded", iteration=2, message="Fixed the race")
    record(1, "stepSucceeded", iteration=2, message="All tests passed")
    record(2, "stepStarted", message="Tracing export key")
    record(3, "stepStarted", message="Checking concurrent requests")
    await ws.send(json.dumps(dict(cursor=56, runs=runs, events=events)))
    await asyncio.to_thread(app.expect, "Duplicate export regression")
    app.click("Duplicate export regression")
    app.expect("Run #188", "Future work")
    app.click("Codex")  # Wait for the first graph fit before comparing the viewport.
    assert app.evaluate("return !!document.querySelector('button[aria-label=Replay]')"), "Missing Replay"
    app.click("Replay")
    app.expect("8 / 8", "Checking concurrent requests")
    graph = "return document.querySelector('.react-flow__viewport').style.transform"
    position = app.evaluate(graph)
    for _ in range(4):
        app.click("Previous event")
    app.expect("4 / 8", "Expected jobs.length to be 1", "Received 2", "Failed",
               "Exit code 1 routes back to Implement fix")
    assert position == app.evaluate(graph), (position, app.evaluate(graph))
    for text in ["Fixed the race", "All tests passed", "Future work", "Tracing export key",
                 "Checking concurrent requests", "Pause", "Cancel", "Retry", "Start Run"]:
        assert text not in app.text(), app.text()
    app.click("Data")
    assert "Iteration 2" not in app.text()
    app.click("Activity")
    for i in range(200):
        record(2 + i % 2, "message", message=f"Later evidence {i}")
    await ws.send(json.dumps(dict(cursor=256, runs=runs, events=events[8:])))
    await asyncio.to_thread(app.expect, "4 / 208", "Received 2")
    assert "Later evidence" not in app.text()
    app.click("Next event")
    app.expect("Fixed the race")
    app.click("Next event")
    app.expect("All tests passed")
    app.click("Next event")
    app.expect("Tracing export key")
    assert "Checking concurrent requests" not in app.text()
    app.click("Next event")
    app.expect("Checking concurrent requests")
    app.click("Live")
    app.expect("Later evidence 199", "Pause")

    # Outer Attempt stays the same through both calls. Each has its own history.
    path = [dict(file="review.workflow.json", stepId="scan", iteration=1, attempt=1)]
    record(4, "stepSucceeded", callPath=path)
    record(4, "callSucceeded", callPath=path)
    record(4, "loopEvaluated", iteration=1, outcome="repeat", reason="Missing verdict")
    record(4, "stepStarted", callPath=[path[0] | dict(iteration=2)])
    record(4, "loopEvaluated", iteration=2, outcome="pause", reason="Budget reached")
    record(4, "branchStepStarted", branchId="isolation", branchStepId="scan", branchAttempt=1)
    record(4, "branchStepStarted", branchId="concurrency", branchStepId="scan", branchAttempt=1)
    record(4, "branchFailed", branchId="isolation", branchStepId="scan", branchAttempt=1,
           error="Future failure")
    await ws.send(json.dumps(dict(cursor=264, runs=runs, events=events[208:])))
    await asyncio.to_thread(app.click, "Evaluate reviews")
    await asyncio.to_thread(app.expect, "Future failure")
    app.click("Replay")
    app.click("Previous event")
    app.expect("PARALLEL BRANCHES", "isolation", "concurrency")
    assert "Future failure" not in app.text()
    for _ in range(4):
        app.click("Previous event")
    app.click("Iterations")
    app.expect("Iteration 1", "Missing verdict")
    assert "Budget reached" not in app.text() and "Iteration 2" not in app.text()
    app.click("Live")
    app.click("Dashboard")
    await layout(app, runs, connect)


async def layout(app, runs, connect):
    def shortcut(key):
        app.evaluate("""window.dispatchEvent(new KeyboardEvent('keydown',
            {key:arguments[0],ctrlKey:true,cancelable:true}))""", key)

    shortcut("b")
    assert not app.evaluate("return !!document.querySelector('nav')?.offsetWidth"), "Sidebar stays open"
    app.click("Light theme")
    app.click("Run tab 188")
    shortcut("j")
    app.click("Diagnostics")
    app.expect("Future failure")
    app.click("Terminal")
    app.expect("tests/export.test.ts:42")
    divider = "const bar=document.querySelector('[aria-label=\"Panel height\"]');"
    height = app.evaluate(divider + "return bar.getAttribute('aria-valuenow')")
    app.evaluate(divider + "bar.dispatchEvent(new KeyboardEvent('keydown',{key:'ArrowUp',bubbles:true}))")
    shortcut("i")
    assert not app.evaluate("return !!document.querySelector('aside')?.offsetWidth")
    await asyncio.to_thread(app.close)
    await asyncio.to_thread(app.launch)
    ws = await connect(0)
    await ws.send(json.dumps(dict(cursor=264, runs=runs, events=[])))
    await asyncio.to_thread(app.expect, "Connected")
    assert app.evaluate("return getComputedStyle(document.documentElement).colorScheme") == "light"
    assert not app.evaluate("return !!document.querySelector('nav')?.offsetWidth")
    app.click("Run tab 188")
    app.expect("Terminal", "Diagnostics")
    assert int(app.evaluate(divider + "return bar.getAttribute('aria-valuenow')")) > int(height)
    assert not app.evaluate("return !!document.querySelector('aside')?.offsetWidth")
    shortcut("i")
    app.expect("Host · linux-01")
    shortcut("j")
    app.click("Charcoal theme")
    app.click("Dashboard")
    shortcut("b")
