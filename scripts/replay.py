"""Installed Replay on a public Watch stream. All events share one clock tick."""
import asyncio
import json
import dbus
from dbus.lowlevel import SignalMessage
from desktop_driver import CTRL, ENTER, UP, eventually
from keyboard import exercise_tabs, walk_focus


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
    record(2, "reviewStarted", message="Tracing export key", head="e862f10", rule="Unanimous", specialty="Data isolation")
    record(3, "reviewStarted", message="Checking concurrent requests", head="e862f10", rule="Unanimous", specialty="Concurrency")
    await ws.send(json.dumps(dict(cursor=56, runs=runs, events=events)))
    await asyncio.to_thread(app.expect, "Duplicate export regression")
    app.click("Duplicate export regression")
    app.expect("Run #188")
    assert "Parallel review" in app.text(), app.text()
    app.expect("Data isolation", "Concurrency", "Unanimous", "0 / 2 verdicts", "e862f10")
    app.click_xpath("//*[contains(@class,'reviews')]//button[.//b='Codex']")
    app.expect("Tracing export key", "Future work")
    assert app.evaluate("return !!document.querySelector('[aria-label=\"Split inspector\"]')"), "Missing split"
    app.click("Split inspector")
    app.expect("Tracing export key", "Checking concurrent requests")
    assert app.evaluate("return document.querySelectorAll('aside [role=tabpanel]').length") == 2
    app.click("Close split")
    app.click("Both reviews")
    app.expect("Checking concurrent requests")
    app.click("Codex")  # Wait for the first graph fit before comparing the viewport.
    assert app.evaluate("return !!document.querySelector('button[aria-label=Replay]')"), "Missing Replay"
    app.click("Replay")
    app.expect("8 / 8", "Checking concurrent requests")
    graph = "return document.querySelector('.cv-world').style.transform"
    original = app.evaluate(graph)
    app.click("Zoom out")
    position = app.evaluate(graph)
    assert position != original, "No zoom change"

    for _ in range(4):
        app.click("Previous event")
    app.expect("4 / 8", "Expected jobs.length to be 1", "Received 2", "Failed",
               "Exit code 1 routes back to Implement fix")
    assert position == app.evaluate(graph), (position, app.evaluate(graph))
    for text in ["Fixed the race", "All tests passed", "Future work", "Tracing export key",
                 "Checking concurrent requests", "Pause", "Cancel", "Retry", "Start Run"]:
        assert text not in app.text(), app.text()
    # The route is told only once it is on record.
    app.expect("WHAT HAPPENS NEXT", "Went to Implement fix")
    app.click("Previous event")
    app.expect("3 / 8", "Received 2")
    assert "Went to" not in app.text(), app.text()
    app.click("Next event")
    app.expect("4 / 8", "Went to Implement fix")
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

    record(3, "reviewVerdict", verdict="Approved", message="Race resolved")
    record(2, "reviewVerdict", verdict="Changes requested", message="Missing user ID")
    await ws.send(json.dumps(dict(cursor=258, runs=runs, events=events[-2:])))
    await asyncio.to_thread(app.expect, "Race resolved")
    app.click("Both reviews")
    app.expect("Approved", "Changes requested", "2 / 2 verdicts", "Missing user ID")
    app.click("Replay")
    app.click("Previous event")
    app.click("Both reviews")
    app.expect("Approved", "1 / 2 verdicts")
    assert "Missing user ID" not in app.text()
    app.click("Live")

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
    await ws.send(json.dumps(dict(cursor=266, runs=runs, events=events[210:])))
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
    print("Journey replay", flush=True)
    app.click("Live")
    app.click("Dashboard")
    return await layout(app, runs, connect, graph, position)


def set_system_theme(scheme):
    """Announce a light or dark setting the way the desktop portal does."""
    changed = SignalMessage("/org/freedesktop/portal/desktop", "org.freedesktop.portal.Settings", "SettingChanged")
    value = {"dark": 1, "light": 2}[scheme]
    changed.append("org.freedesktop.appearance", "color-scheme", dbus.UInt32(value, variant_level=1))
    bus = dbus.SessionBus()
    bus.send_message(changed)
    bus.flush()


def expect_theme(app, choice, scheme):
    eventually(lambda: app.evaluate("""
        return [document.querySelector('footer select').value,
            getComputedStyle(document.documentElement).colorScheme];
    """) == [choice, scheme])


async def layout(app, runs, connect, graph, position):
    app.key(CTRL, "b")
    assert not app.evaluate("return !!document.querySelector('nav')?.offsetWidth"), "Sidebar stays open"
    # A new installation follows the system, without a reload.
    assert app.names("footer select") == ["Theme"]
    for scheme in ("dark", "light"):
        set_system_theme(scheme)
        expect_theme(app, "System", scheme)
    app.click("Run tab #188")
    app.click("Codex")
    assert app.evaluate(graph) == position, "Run tab lost viewport"
    app.key(CTRL, "j")
    app.click("Diagnostics")
    app.expect("Future failure")
    app.click("Terminal")
    app.expect("tests/export.test.ts:42")
    exercise_tabs(app, ".bottom", ["Terminal", "Logs", "Diagnostics"])
    walk_focus(app)
    divider = "const bar=document.querySelector('[aria-label=\"Panel height\"]');"
    height = app.evaluate(divider + "return bar.getAttribute('aria-valuenow')")
    app.click_xpath("//*[@aria-label='Panel height']")
    app.key(UP)
    app.key(CTRL, "i")
    assert not app.evaluate("return !!document.querySelector('aside')?.offsetWidth")
    app.evaluate("document.querySelector('footer select').focus()")
    app.key("D")
    app.key(ENTER)
    expect_theme(app, "Dark", "dark")
    set_system_theme("light")
    await asyncio.to_thread(app.close)
    await asyncio.to_thread(app.launch)
    ws = await connect(0)
    await ws.send(json.dumps(dict(cursor=266, runs=runs, events=[])))
    await asyncio.to_thread(app.expect, "Connected")
    expect_theme(app, "Dark", "dark")
    assert not app.evaluate("return !!document.querySelector('nav')?.offsetWidth")
    app.click("Run tab #188")
    app.expect("Terminal", "Diagnostics")
    assert int(app.evaluate(divider + "return bar.getAttribute('aria-valuenow')")) > int(height)
    assert not app.evaluate("return !!document.querySelector('aside')?.offsetWidth")
    app.key(CTRL, "i")
    assert app.evaluate("return !!document.querySelector('aside')?.offsetWidth")
    app.key(CTRL, "j")
    print("Journey layout", flush=True)
    app.click("Dashboard")
    app.key(CTRL, "b")

    await notifications(app, ws, runs)
    return ws


async def notifications(app, ws, runs):
    app.click("Run tab #188")
    assert app.evaluate("return !!document.querySelector('button[title=Notifications]')"), "Missing alerts"
    app.click_xpath("//button[@title='Notifications']")
    app.click("Preferences")
    app.expect("Issue to PR", "Quiet hours", "Group related alerts", "Questions", "Thresholds")
    app.click("Stalls On")
    app.click("Close notifications")
    app.click("Dashboard")
    events = [dict(seq=267+i, at=1797500101000, runId=188, stepId="Claude Code", attempt=1,
                   kind=kind, message=text) for i, (kind, text) in enumerate([
                       ("retryScheduled", "Try again later"), ("interventionRequired", "Sign in again"),
                       ("deploymentFailed", "Check deployment"), ("thresholdExceeded", "Budget exceeded"),
                       ("stalled", "Muted stall"), ("sessionWaiting", "Which export key?"),
                       ("sessionWaiting", "Use a lock?"), ("sessionWaiting", "Private question")])]
    events[0]["recovery"] = dict(category="rateLimit", nextAction="Wait")
    events[1]["recovery"] = dict(category="authentication", nextAction="Sign in")
    events[-1]["visibility"] = "restricted"
    await ws.send(json.dumps(dict(cursor=274, runs=runs, events=events)))
    await asyncio.to_thread(app.expect, "Use a lock?")
    app.click_xpath("//button[@title='Notifications']")
    app.expect("Questions · 2", "Sign in again", "Try again later", "Check deployment", "Budget exceeded")
    assert "Muted stall" not in app.text() and "Private question" not in app.text()
    app.click_xpath("//dialog[@open]//button[contains(.,'Which export key?')]")
    app.expect("Run #188", "Which export key?", "Claude Code")
    assert app.evaluate("return document.querySelector('aside h1').textContent") == "Claude Code"
    app.click_xpath("//button[@title='Notifications']")
    app.click_xpath("//dialog[@open]//button[contains(.,'Approve production deploy')]")
    app.expect("Run #183", "Awaiting owner approval")

    # A private notification-daemon substitute returns its Open action.
    app.click("Run tab #188")
    app.click_xpath("//button[@title='Notifications']")
    app.click("Preferences")
    assert "Linux notifications" in app.text(), app.text()
    def check(name):
        app.call(app.element(f"//input[@aria-label='{name}']") + "/click", {})
    check("Linux notifications")
    check("Quiet hours")
    app.evaluate("""
        for (const input of document.querySelectorAll('input[type=time]')){
          Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(input,"00:00")
          input.dispatchEvent(new Event('input',{bubbles:true}))
          input.dispatchEvent(new Event('change',{bubbles:true}))
        }""")
    app.click("Close notifications")
    app.click("Claude Code")
    question = events[-2] | dict(seq=275, message="Hold for later")
    await ws.send(json.dumps(dict(cursor=275, runs=runs, events=[question])))
    await asyncio.to_thread(app.expect, "Hold for later")
    assert not app.evaluate("return !!document.querySelector('[role=status]')")
    app.click_xpath("//button[@title='Notifications']")
    await asyncio.to_thread(app.expect, "Hold for later")
    app.click("Preferences")
    assert app.evaluate("return document.querySelector('input[aria-label=\"Quiet hours\"]').checked")
    check("Quiet hours")
    app.click("Close notifications")
    app.click("Dashboard")
    assert "Hold for later" not in app.text()
    question.update(seq=276, message="Open Claude session")
    await ws.send(json.dumps(dict(cursor=276, runs=runs, events=[question])))
    await asyncio.to_thread(app.expect, "Run #188", "Open Claude session")
    print("Journey notifications", flush=True)

    # Unknown deployment outcomes stay paused until a status check resolves them.
    unknown = dict(seq=277, at=1797500102000, runId=188, stepId="Evaluate reviews", attempt=1,
                   kind="deploymentUnknown", operation={"id": "attempt-7"}, reason="Status unavailable")
    verified = unknown | dict(seq=278, kind="deploymentVerified", reason="Deployment complete")
    await ws.send(json.dumps(dict(cursor=278, runs=runs, events=[unknown, verified])))
    await asyncio.to_thread(app.click, "Evaluate reviews")
    await asyncio.to_thread(app.expect, "Deployment verified")
    app.click("Replay")
    app.click("Previous event")
    assert "Paused" in app.text(), app.text()
    app.expect("Status unavailable", "attempt-7")
    assert "Deployment verified" not in app.text() and "Resume to check" not in app.text()
