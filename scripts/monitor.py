"""Drive the installed desktop against representative Watch frames on a private socket."""
import asyncio
import json
from replay import exercise_replay
from desktop_driver import ALT, DOWN, ESCAPE, RIGHT, UP, eventually
from keyboard import exercise_tabs, walk_focus

from websockets import unix_serve


START = 1797500000000


def step(name, status, **context):
    attempt = dict(number=1, status=status, startedAt=START, **context)
    return dict(id=name, host="linux-01", attempts=[attempt])


def run(number, project, title, status, steps):
    return dict(id=number, project=project, title=title, workflow="Issue to PR",
                coordinator="linux-01", startedAt=START, status=status, steps=steps)


def event(seq, step_id, message, **details):
    return dict(seq=seq, at=START + seq * 1000, runId=184, stepId=step_id,
                attempt=1, kind="command", message=message) | details


async def monitor(app, socket_path):
    connections = asyncio.Queue()

    async def watch(ws):
        request = json.loads(await ws.recv())
        if request == {"op": "projects"}:
            await ws.send(json.dumps({"projects": []}))
            await ws.wait_closed()
            return
        await connections.put((ws, request))
        await ws.wait_closed()

    async def connect(after):
        ws, request = await asyncio.wait_for(connections.get(), 10)
        assert request == {"op": "watch", "after": after}, request
        return ws

    steps = [step("Implement fix", "succeeded"),
             step("Run tests", "failed", reason="Concurrent requests failed",
                  routing="Exit code 1 routes back to Implement fix", finishedAt=START + 3000)]
    failed = run(184, "Relay", "Prevent duplicate exports", "failed", steps)
    deploy = run(183, "FilmHub", "Deploy & verify", "paused", [
        step("Build", "succeeded"), step("Approval", "waiting", reason="Awaiting owner approval")])
    secret = "NEVER_SHOW_THIS"
    deploy["decisions"] = [dict(stepId="Approval", title="Approve production deploy"),
                           dict(stepId="Approval", title=secret, visibility="restricted")]
    review = run(185, "Relay", "Fix duplicate exports", "running", [
        step("Run tests", "succeeded"),
        step("Codex", "running", reason="Tracing the export key"),
        step("Claude Code", "running", reason="Checking concurrent requests"),
        step("Evaluate reviews", "waiting", reason="Both approvals required")])
    review["steps"][0]["next"] = [{"to": "Codex"}, {"to": "Claude Code"}]
    for reviewer in review["steps"][1:3]:
        reviewer["next"] = [{"to": "Evaluate reviews"}]
    branch = run(186, "Relay", "Route tests", "succeeded", [
        step("Check", "succeeded"), dict(id="Publish", host="linux-01", attempts=[]),
        step("Repair", "succeeded")])
    branch["snapshot"] = dict(definition=dict(name="Route tests", steps=[
        dict(id="Check", next=[dict(to="Publish"), dict(to="Repair")]),
        dict(id="Publish"), dict(id="Repair")]))
    runs = [branch, review, failed, deploy]
    assertion = event(1, "Run tests", "Concurrent requests", exitCode=1,
                      stderr="FAIL tests/export.test.ts:42\nExpected jobs.length to be 1\nReceived 2")

    # Like the service, never send a Ping. The websockets default sends one
    # after twenty seconds, and the desktop reconnects without that frame.
    async with unix_serve(watch, path=socket_path, ping_interval=None, close_timeout=0.2):
        await asyncio.to_thread(app.launch)
        ws = await connect(0)
        await ws.send(json.dumps(dict(cursor=1, runs=runs, events=[assertion])))
        await asyncio.to_thread(app.expect, "Needs attention", "Active runs", "Recent runs",
                                "Prevent duplicate exports", "Failed", "Relay")
        assert secret not in app.evaluate("return document.body.innerHTML")
        app.legible()
        rows = app.names(".summary")
        for row, start in zip(rows, [
                "Deploy & verify Waiting for your decision: Approve production deploy. FilmHub · #183 · Issue to PR Paused Review 1 step done Started ",
                "Fix duplicate exports Running Codex and Claude Code. Relay · #185 · Issue to PR Running 1 step done Started ",
                "Route tests Finished. Relay · #186 · Issue to PR Succeeded ",
                "Prevent duplicate exports Stopped at Run tests. Concurrent requests failed. Relay · #184 · Issue to PR Failed "], strict=True):
            assert row.startswith(start), rows
        walk_focus(app)
        app.click("Prevent duplicate exports")
        app.expect("Implement fix", "Run tests", "Concurrent requests failed",
                   "Exit code 1 routes back to Implement fix", "tests/export.test.ts:42",
                   "Expected jobs.length to be 1", "Received 2", "Duration 3 s")
        app.legible()
        app.click("Dashboard")
        app.click("Deploy & verify")
        app.expect("Run #183", "Waiting for your decision: Approve production deploy.", "Awaiting owner approval")
        app.click("Dashboard")
        app.click("Relay")
        app.expect("Fix duplicate exports", "Running Codex and Claude Code.")
        assert "Approve production deploy" not in app.text()
        assert app.evaluate("return document.querySelector('.inbox-count')?.textContent") == "1"
        app.click("Fix duplicate exports")
        app.expect("Run #185", "Running Codex and Claude Code.", "1 step done", "Tracing the export key")
        app.click("Claude Code")
        app.expect( "Checking concurrent requests", "Evaluate reviews")
        codex = review["steps"][1]
        codex["attempts"][0].update(status="failed", iteration=1, reason="Review interrupted")
        codex["attempts"].append(dict(number=2, iteration=1, startedAt=START + 42000,
                                      status="running", reason="Reading tests"))
        history = [event(i, "Codex", f"Inspect file {i}", runId=185, iteration=1)
                   for i in range(2, 42)]
        history.append(event(42, "Claude Code", "Concurrent requests passed", runId=185))
        history.append(event(43, "Codex", "Retry started", runId=185, iteration=1, attempt=2))
        await ws.send(json.dumps(dict(cursor=43, runs=runs, events=history)))
        await asyncio.to_thread(app.expect, "Concurrent requests passed")
        assert "Retry started" not in app.text()
        app.click("Codex")
        app.expect("Retry started")
        app.click("Iteration 1 · Attempt 1")
        app.expect("Review interrupted", "Inspect file 41", "Iteration 1")
        app.click("Stop following")
        pane = "const list = document.querySelector('aside [role=tabpanel]');"
        assert app.evaluate(pane + "list.scrollTop = 75; return list.scrollTop") == 75
        await ws.close()
        app.expect("Offline")
        ws = await connect(43)
        codex["attempts"].append(dict(number=1, iteration=2, startedAt=START + 44000,
                                      status="running", reason="Checking fix"))
        missed = event(44, "Codex", "Recheck export", runId=185, iteration=2)
        await ws.send(json.dumps(dict(cursor=44, runs=runs, events=[history[-1], missed])))
        await asyncio.to_thread(app.expect, "Connected", "Inspect file 41")
        assert app.evaluate(pane + "return list.scrollTop") == 75
        assert "Recheck export" not in app.text()
        app.click("Resume following")
        app.expect("Inspect file 41")
        assert app.evaluate(pane + "return list.scrollTop + list.clientHeight >= list.scrollHeight - 1")
        app.click("Iteration 1 · Attempt 2")
        assert app.text().count("Retry started") == 1
        print("Journey watch", flush=True)
        app.click("Iteration 2 · Attempt 1")
        app.expect("Recheck export", "Checking fix")
        assert "Inspect file 41" not in app.text()
        codex["attempts"][-1].update(
            workspace="/work/relay", branch="fix/482", profile="Read-only",
            inputs=[dict(value="e862f10", source="Implement fix.outputs.head"),
                    dict(value=secret, sensitive=True)],
            outputs=dict(approved=False, apiKey=secret),
            artifacts=[], diff="+  return jobs.insertOrGet(key);")
        restricted = event(45, "Codex", secret, runId=185, iteration=2, visibility="restricted",
                           stdout=secret)
        tool = event(46, "Codex", "Read test", runId=185, iteration=2, kind="tool",
                     tool="read_file", arguments=dict(path="export.ts", password=secret),
                     result="Found two jobs", stdout="Authorization: Bearer " + secret)
        await ws.send(json.dumps(dict(cursor=46, runs=runs, events=[restricted, tool])))
        await asyncio.to_thread(app.expect, "Read test", "read_file", "export.ts", "Found two jobs",
                                "Restricted")
        assert secret not in app.evaluate("return document.body.innerHTML")
        app.click("Data")
        app.expect("Implement fix.outputs.head", "e862f10", "Approved", "false", "Redacted")
        assert secret not in app.evaluate("return document.body.innerHTML")
        app.click("Changes")
        app.expect("Artifacts", "Empty", "return jobs.insertOrGet(key)")
        app.click("Details")
        app.expect("/work/relay", "fix/482", "Read-only")
        app.click("Evaluate reviews")
        app.expect("Both approvals required")
        app.click("Changes")
        app.expect("Unavailable")
        route = event(47, "Check", "Condition evaluated", runId=186, kind="routed",
                      to="Repair", conditions=[dict(rule={"ref": "steps.Check.outputs.passed",
                                                          "equals": True},
                                                    value=False, matched=False)])
        await ws.send(json.dumps(dict(cursor=47, runs=runs, events=[route])))
        app.click("Dashboard")
        app.click("Route tests")
        app.expect("Skipped", "steps.Check.outputs.passed", "false", "→ Repair",
                   "WHAT HAPPENS NEXT", "Went to Repair")
        app.click("Publish")
        app.expect("Check selected Repair", "Skipped", "No activity recorded")
        exercise_tabs(app, "aside", ["Activity", "Data", "Changes", "Details"])
        assert app.evaluate("""
            const follow = [...document.querySelectorAll('aside .tabs button')].find(b => b.innerText === 'Stop following');
            return follow.role !== 'tab' && !follow.closest('[role=tablist]');
        """)
        heading = "return document.querySelector('aside h1').textContent"
        app.key(ALT, UP)
        assert app.evaluate(heading) == "Check"
        app.key(ALT, DOWN)
        assert app.evaluate(heading) == "Publish"
        app.key(ALT, DOWN)
        app.expect("Host · linux-01")
        assert app.evaluate("return document.querySelector('aside h1').textContent") == "Repair"
        divider = "const divider=document.querySelector('[role=separator]');"
        # Until resized, the stylesheet splits the view; a resize is kept.
        initial = int(app.evaluate(divider + "return divider.getAttribute('aria-valuenow')"))
        assert abs(initial - app.evaluate("""
            const split = document.querySelector('.split');
            return 100 * split.firstElementChild.getBoundingClientRect().width / split.clientWidth;
        """)) <= 1, initial
        app.click_xpath("//*[@role='separator']")
        app.key(RIGHT)
        # The divider reports the width measured after the next layout.
        resized = str(min(65, initial + 2))
        eventually(lambda: app.evaluate(divider + "return divider.getAttribute('aria-valuenow')") == resized)
        app.key(ESCAPE)
        app.expect("Dashboard")
        app.click("Route tests")
        assert app.evaluate(divider + "return divider.getAttribute('aria-valuenow')") == resized
        app.click("Dashboard")
        batch = step("Delivery", "running")
        batch["parallel"] = dict(concurrency=1, branches=[
            dict(id="base", status="running", current=0, waitingFor=[], milestones=["pullRequestMerged"],
                 steps=[step("verify", "running")]),
            dict(id="child", status="blocked", current=0, milestones=[], steps=[],
                 waitingFor=[dict(branchId="base", milestone="deploymentVerified")]),
            dict(id="other", status="ready", current=0, waitingFor=[], milestones=[], steps=[]),
            dict(id=secret, visibility="restricted")])
        batch["parallel"]["branches"][0]["workspace"] = dict(branch="agent-graph/writer-1", path="/private/one")
        batch["parallel"]["integration"] = dict(status="merging", workspace=dict(branch="agent-graph/join", path="/private/join"))
        parallel = run(187, "Relay", "Parallel delivery", "running", [batch])
        # The Workflow the Run froze, so the picture draws one card per path.
        lane = [dict(id="verify", name="verify", waitSeconds=1)]
        parallel["snapshot"] = dict(definition=dict(name="Parallel delivery", steps=[
            dict(id="Delivery", parallel=dict(concurrency=1, branches=[
                dict(id=path, steps=lane) for path in ("base", "child", "other")]))]))
        runs.append(parallel)
        reached = event(48, "Delivery", "Milestone reached", runId=187, branchId="base",
                        branchStepId="merge", branchAttempt=1, milestone="pullRequestMerged")
        await ws.send(json.dumps(dict(cursor=48, runs=runs, events=[reached])))
        await asyncio.to_thread(app.expect, "Parallel delivery")
        app.click("Parallel delivery")
        app.expect("1 / 1 active", "Waiting for base · deploymentVerified",
                   "Waiting for capacity", "pullRequestMerged", "verify",
                   "agent-graph/writer-1", "Integration · merging", "/private/join")
        app.legible()
        assert secret not in app.evaluate("return document.body.innerHTML")
        app.click("Dashboard")
        ws = await exercise_replay(app, ws, runs, connect)
        app.click("Dashboard")
        await exercise_session(app, ws, runs, connections)
        from review_inspector import exercise_reviews
        await exercise_integration_replay(app, ws, runs)
        app.click("Dashboard")
        url = "https://github.com/test/demo/actions/runs/42"
        output = dict(status="succeeded", environment="Test East", url=url, mergeRevision="c" * 40)
        runs.insert(0, run(195, "Relay", "Verify deployment", "succeeded", [
            step("Verify", "succeeded", outputs=output)]))
        verified = event(318, "Verify", "Deployment succeeded", kind="githubFinished",
                         runId=195, github=output)
        await ws.send(json.dumps(dict(cursor=318, runs=runs, events=[verified])))
        await asyncio.to_thread(app.expect, "Verify deployment")
        app.click("Verify deployment")
        app.expect("Test East", "Open Actions run")
        app.click("Open Actions run")
        opened = socket_path.parents[3] / "opened-url"
        app.expect("Opened Actions run")
        assert opened.read_text() == url
        await exercise_announcements(app, ws, runs)
        await exercise_reviews(app, ws, runs, 322)
        app.close()


async def exercise_announcements(app, ws, runs):
    """What a screen reader hears of the open Run: names, then news."""
    app.click("Dashboard")
    secret = "NEVER_ANNOUNCE_THIS"
    ended = dict(finishedAt=START + 3000)
    steps = [step("Build", "succeeded", **ended), step("Lint", "failed", **ended),
             step("Scan", "cancelled", **ended), dict(id="Notify", status="skipped", host="linux-01", attempts=[]),
             step("Ship", "paused"), step("Verify", "running"), dict(id="Report", host="linux-01", attempts=[]),
             dict(id=secret, visibility="restricted", host="linux-01", attempts=[])]
    ship = run(196, "Relay", "Announce release", "running", steps)
    runs.insert(0, ship)

    async def send(seq, step_id, message, **details):
        news = event(seq, step_id, message, runId=196, **details)
        await ws.send(json.dumps(dict(cursor=seq, runs=runs, events=[news])))

    def quiet():
        # Only failures of a control the reader used may interrupt.
        return app.evaluate("""return !document.querySelector(
            'aside [role=alert], aside [role=status], aside [aria-live]')""")

    await send(319, "Build", "Build finished")
    await asyncio.to_thread(app.expect, "Announce release")
    app.click("Announce release")
    app.expect("Run #196")
    assert app.names(".cv-body") == [
        "Manual start", "Build 3s Succeeded", "Lint Failed · 3s", "Scan Cancelled", "Notify Skipped",
        "Ship Paused", "Verify Running", "Report Waiting"], app.names(".cv-body")
    shapes = app.evaluate("""return [...document.querySelectorAll('.cv-card .cv-mark path')]
        .map(path => path.getAttribute('d'))""")
    assert len(shapes) == len(set(shapes)) == 7, shapes
    assert app.announced() == ""

    # A live entry, even a failed one, is no news.
    await send(320, "Verify", "Checking the release", error="Probe refused")
    app.click("Verify")
    await asyncio.to_thread(app.expect, "Probe refused")
    assert app.announced() == "" and quiet()

    ship["status"] = "paused"
    ship["authorization"] = dict(trust="onChange", revision="e" * 64, pending=dict(
        kind="gate", stepId="Report", id="report-1", detail="Send the report",
        source=dict(file="release.workflow.json"), changes=[]))
    ship["decisions"] = [dict(stepId="Report", title=secret, visibility="restricted")]
    await send(321, "Verify", "Release checked")
    await asyncio.to_thread(app.expect, "Let Report proceed?")
    assert app.announced() == "Status: Paused. Let Report proceed?", app.announced()

    # Neither scrubbing nor a change that arrives meanwhile speaks in Replay.
    app.click("Replay")
    app.click("Previous event")
    app.expect("2 / 3")
    assert app.announced() == "" and quiet()
    ship.update(status="cancelled", authorization=None, decisions=[], finishedAt=START + 5000)
    await send(322, "Verify", "Release stopped")
    await asyncio.to_thread(app.expect, "2 / 4")
    app.click("Next event")
    app.expect("3 / 4")
    assert app.announced() == ""
    app.click("Live")
    app.expect("Cancelled")
    assert app.announced() == "Status: Cancelled", app.announced()
    assert secret not in app.evaluate("return document.documentElement.outerHTML")


async def exercise_session(app, ws, runs, connections):
    session = dict(provider="codex", id="conversation", model="fixture", effort="high", turn="turn1")
    waiting = dict(session, actions=["reply", "interrupt"], request="Which module?")
    question = step("Inspect", "running", session=waiting)
    runs.append(run(189, "Relay", "Session actions", "running", [question]) | dict(workflow="Inspect code"))

    def activity(seq, kind, data):
        return dict(seq=seq, at=START, runId=189, stepId="Inspect", attempt=1, kind=kind, data=data)

    events = [activity(279, "sessionStarted", dict(session, actions=["redirect", "interrupt"])),
              activity(280, "agentMessage", dict(text="Reading the module")),
              activity(281, "agentTerminal", dict(stdout="module found")),
              activity(282, "agentChanges", dict(status="M module.ts", head="e862f10")),
              activity(283, "sessionWaiting", waiting)]
    await ws.send(json.dumps(dict(cursor=283, runs=runs, events=events)))
    await asyncio.to_thread(app.expect, "Session actions")
    app.click("Notifications")
    assert "Which module?" in app.text(), app.text()
    app.click_xpath("//dialog[@open]//button[contains(.,'Which module?')]")
    app.expect("Run #189", "Which module?", "Reply", "Interrupt")
    app.legible()
    app.click("Bottom panel")
    app.click("Terminal")
    output = "return document.querySelector('.bottom .output').innerText"
    assert "module found" in app.evaluate(output), app.evaluate(output)
    app.click("Replay")
    app.expect("5 / 5", "Which module?", "Reading the module")
    controls = """return !!document.querySelector(
        'textarea[name=sessionText],section[aria-label="Agent Session"]')"""
    assert not app.evaluate(controls)
    app.click("Previous event")
    app.click("Changes")
    app.expect("M module.ts")
    assert "Which module?" not in app.text()
    app.click("Previous event")
    app.expect("3 / 5", "module found")
    assert "M module.ts" not in app.text()
    app.click("Previous event")
    app.expect("2 / 5", "Reading the module")
    assert not app.evaluate(controls)
    for future in ["Which module?", "M module.ts", "module found", "Reply", "Interrupt", "Cancel"]:
        assert future not in app.text(), app.text()
    app.click("Details")
    assert "Which module?" not in app.text()
    app.click("Live")
    app.expect("Reply", "Interrupt")
    app.call(app.element("//textarea[@name='sessionText']") + "/value", {"text": "exports"})
    await asyncio.to_thread(app.click, "Reply")
    peer, action = await asyncio.wait_for(connections.get(), 5)
    assert action == dict(op="sessionAction", id=189, turn="turn1", action="reply", text="exports"), action
    waiting["actions"] = []
    await peer.send(json.dumps({"run": runs[-1]}))

    # The latest Run and its completed Attempt arrive while Replay is paused.
    # Even at equal timestamps the result belongs only to its own event.
    app.click("Replay")
    app.expect("5 / 5")
    result = dict(answer="Resolved exports")
    question["attempts"][0].update(status="succeeded", finishedAt=START, outputs=result)
    runs[-1].update(status="succeeded", finishedAt=START)
    finished = [activity(284, "sessionAction", dict(turn="turn1", action="reply", text="exports")),
                dict(seq=285, at=START, runId=189, stepId="Inspect", attempt=1, kind="agentResult", result=result),
                dict(seq=286, at=START, runId=189, stepId="Inspect", attempt=1, kind="stepSucceeded")]
    await ws.send(json.dumps(dict(cursor=286, runs=runs, events=finished)))
    await asyncio.to_thread(app.expect, "5 / 8")
    assert not app.evaluate(controls)
    assert "Resolved exports" not in app.text()
    app.click("Data")
    assert "Resolved exports" not in app.text()
    app.click("Next event")
    app.expect("Session action")
    assert "Resolved exports" not in app.text()
    app.click("Next event")
    app.expect("Resolved exports")
    app.click("Next event")
    app.click("Data")
    app.expect("Resolved exports")
    app.click("Dashboard")
    await exercise_terminal(app, ws, runs)


async def exercise_terminal(app, ws, runs):
    runs.insert(0, run(190, "Relay", "Stream command", "running", [step("Build", "running")]))

    async def send(first, last):
        chunks = [dict(seq=i, runId=190, stepId="Build", attempt=1, at=START + i,
                       kind="commandOutput", stdout=f"Building target {i}\n")
                  for i in range(first, last + 1)]
        await ws.send(json.dumps(dict(cursor=last, runs=runs, events=chunks)))

    await send(287, 287)
    await asyncio.to_thread(app.expect, "Stream command")
    app.click("Stream command")
    app.expect("Building target 287")
    panel = "const pane = document.querySelector('.bottom .output');"
    at_end = panel + "return pane.scrollTop > 0 && pane.scrollTop + pane.clientHeight >= pane.scrollHeight - 1"
    await send(288, 302)
    await asyncio.to_thread(app.expect, "Building target 302")
    assert app.evaluate(at_end), "Terminal did not follow streamed output"
    app.click("Stop following output")
    assert app.evaluate(panel + "pane.scrollTop = 55; return pane.scrollTop") == 55
    await send(303, 304)
    await asyncio.to_thread(app.expect, "Building target 304")
    assert app.evaluate(panel + "return pane.scrollTop") == 55
    app.click("Resume following output")
    assert app.evaluate(at_end)
    app.click("Dashboard")
    await exercise_interventions(app, ws, runs)


async def exercise_interventions(app, ws, runs):
    # A refused write ends Attempt 1. An uncertain write pauses Attempt 2
    # until verification. Neither decision can expose the final result early.
    auth = dict(category="authentication", nextAction="Sign in again, then resume from the desktop")
    unknown = dict(category="unknown", nextAction="Inspect the remote outcome. Resume to verify again or cancel")
    write = step("Write", "failed", finishedAt=START, recovery=auth, error="Authentication failed")
    write["attempts"].append(dict(number=2, status="succeeded", startedAt=START, finishedAt=START,
                                  outputs={"receipt": "confirmed-write"}))
    runs.insert(0, run(191, "Relay", "Write recovery", "succeeded", [write]))
    history = [
        dict(kind="interventionRequired", attempt=1, recovery=auth, error="Authentication failed"),
        dict(kind="resumed", attempt=1, reason="authentication"),
        dict(kind="stepStarted", attempt=2),
        dict(kind="interventionRequired", attempt=2, recovery=unknown, error="Outcome unknown"),
        dict(kind="resumed", attempt=2, reason="unknown"),
        dict(kind="writeConfirmed", attempt=2),
        dict(kind="stepSucceeded", attempt=2),
    ]
    events = [dict(seq=305+i, at=START, runId=191, stepId="Write", **e) for i, e in enumerate(history)]
    paused = dict(write, attempts=[write["attempts"][0], dict(
        number=2, status="running", startedAt=START, recovery=unknown, error="Outcome unknown")])
    before = [dict(runs[0], status="paused", steps=[paused]), *runs[1:]]
    await ws.send(json.dumps(dict(cursor=308, runs=before, events=events[:4])))
    await asyncio.to_thread(app.expect, "Write recovery")
    app.click("Write recovery")
    app.click("Replay")
    app.expect("4 / 4", "Attempt 2")
    app.click("Attempt 1")
    app.expect("Sign in again", "Authentication failed")
    await ws.send(json.dumps(dict(cursor=311, runs=runs, events=events[4:])))
    await asyncio.to_thread(app.expect, "4 / 7", "Sign in again", "Authentication failed")
    assert app.evaluate("""
        return document.querySelector('aside .identity button[aria-pressed=true]').innerText
            === 'Attempt 1'
    """)
    assert "confirmed-write" not in app.text()
    app.click("Attempt 2")
    pane = "return document.querySelector('aside .identity').innerText"
    app.expect("Inspect the remote outcome", "Outcome unknown")
    assert "Paused" in app.evaluate(pane), app.text()
    assert not app.evaluate("return !!document.querySelector('header button.resume,header button.cancel')")
    app.click("Next event")
    assert "Running" in app.evaluate(pane) and "Outcome unknown" not in app.evaluate(pane)
    app.click("Data")
    assert "confirmed-write" not in app.text()
    for _ in range(4):
        app.click("Previous event")
    app.expect("Paused", "Sign in again", "Authentication failed")
    assert "Failed" in app.evaluate(pane) and "Attempt 2" not in app.text()


async def exercise_integration_replay(app, ws, runs):
    app.click("Dashboard")
    writer = dict(branch="agent-graph/writer", path="/private/writer")
    candidate = dict(branch="agent-graph/candidate", path="/private/candidate")
    validation = dict(exitCode=0, stdout="combined checks passed")
    batch = step("Implement", "succeeded")
    batch["parallel"] = dict(concurrency=1, branches=[
        dict(id="api", status="succeeded", workspace=writer, current=0,
             waitingFor=[], milestones=[], steps=[step("edit", "succeeded")])],
        integration=dict(status="integrated", workspace=candidate, head="abcd1234", validation=validation))
    runs.insert(0, run(194, "Relay", "Writer integration", "succeeded", [batch]))
    history = [
        dict(kind="branchWorkspace", branchId="api", workspace=writer),
        dict(kind="branchSucceeded", branchId="api", branchStepId="edit", branchAttempt=1),
        dict(kind="integrationStarted", workspace=candidate),
        dict(kind="validationStarted", head="abcd1234"),
        dict(kind="validationFinished", result=validation),
        dict(kind="integrated", head="abcd1234"),
    ]
    events = [dict(seq=312+i, at=START, runId=194, stepId="Implement", attempt=1, **e)
              for i, e in enumerate(history)]
    await ws.send(json.dumps(dict(cursor=317, runs=runs, events=events)))
    await asyncio.to_thread(app.expect, "Writer integration")
    app.click("Writer integration")
    app.click("Replay")
    app.expect("Integration · integrated", "Validation result", "/private/writer", "/private/candidate")
    app.click("Previous event")
    app.expect("Integration · validating", "Validation result")
    app.click_xpath("//summary[normalize-space(.)='Validation result']")
    app.expect("combined checks passed")
    app.click("Previous event")
    app.expect("4 / 6", "abcd1234")
    assert "Validation result" not in app.text() and "combined checks passed" not in app.text()
    app.click("Previous event")
    app.expect("Integration · merging")
    assert "abcd1234" not in app.text()
    app.click("Previous event")
    app.expect("2 / 6", "/private/writer")
    assert "/private/candidate" not in app.text()
