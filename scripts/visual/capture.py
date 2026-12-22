"""Synthetic installed views. Only the separate proposal command writes PNGs."""
import asyncio
import base64
import json
from pathlib import Path
import sys

from websockets import unix_serve
from desktop_driver import TAB, eventually
from monitor import event, step, run
from .compare import prerequisites, rgb, compare, Setup

HERE = Path(__file__).parent
DESKTOP = (1120, 864)
NARROW = (712, 811)


def viewport(app, size):
    width, height = size
    app.call(app.session + "/window/rect", dict(width=width, height=height))
    eventually(lambda: app.evaluate("return [innerWidth,innerHeight,devicePixelRatio]") == [width, height, 1])
    app.evaluate("""
        const style = document.createElement("style");
        style.textContent = "*,*::before,*::after{animation:none!important;transition:none!important;caret-color:transparent!important}";
        document.head.append(style);
    """)


def history():
    steps = [dict(id=f"Step {i}", attempts=[], host="linux-01") for i in range(500)]
    steps[0] = step("Verify concurrent requests across independent workspaces", "running")
    large = run(180, "Relay", "Scale exercise", "running", steps)
    gate = run(183, "Relay", "Deployment", "paused", [step("Ship", "waiting")])
    gate["authorization"] = dict(trust="onChange", revision="e"*64, pending=dict(
        kind="gate", stepId="Ship", id=1, detail="Publish the reviewed build",
        source=dict(file="release.workflow.json")))
    review = run(192, "Relay", "Independent reviews", "running", [step("assess", "running")])
    path = [dict(file="review.workflow.json", stepId="evaluate", iteration=1, attempt=1)]
    rows = [dict(id="Codex", provider="codex", model="fixture", effort="high", area="Data isolation"),
            dict(id="Claude Code", provider="claude", model="fixture", effort="high", area="Concurrency")]
    events = [event(1, "assess", "reviewStarted", kind="reviewStarted", runId=192, callPath=path,
                    data=dict(repository="test/demo", base="a"*40, head="e862f10"+"b"*33,
                              reviewers=rows, strategy="specialized", diff="+insertOrGet(key)"))]
    for index, message in enumerate(["Tracing the export key", "Auditing concurrent requests"]):
        for kind, data in [("reviewerStarted", dict(prompt="Inspect")), ("agentMessage", dict(text=message))]:
            events.append(event(len(events)+1, "assess", kind, kind=kind, runId=192,
                                callPath=path, reviewerIndex=index, data=data))
    events.extend([event(6, "Implement fix", "Saved fix", kind="stepSucceeded"),
                   event(7, "Run tests", "Running tests", kind="stepStarted"),
                   event(8, "Run tests", "Concurrent requests", exitCode=1,
                         stderr="FAIL tests/export.test.ts:42\nExpected jobs.length to be 1\nReceived 2")])
    saved, started, ended = (item["at"] for item in events[-3:])
    failed = run(184, "Relay", "Prevent duplicate exports", "failed", [
        step("Implement fix", "succeeded", finishedAt=saved),
        step("Run tests", "failed", reason="Concurrent requests failed",
             routing="Exit code 1 routes back to Implement fix", finishedAt=ended)])
    failed["steps"][1]["attempts"][0]["startedAt"] = started
    failed["finishedAt"] = ended
    return dict(cursor=8, runs=[large, gate, review, failed], events=events)


class Gallery:
    def __init__(self, output, selected=()):
        self.selected = selected
        prerequisites()
        self.output = output
        self.frames = []
        if output:
            output.mkdir(mode=0o700)

    def capture(self, app, name, size):
        app.call(app.session + "/execute/async", {"script": """
          const done = arguments[0];
          document.fonts.ready.then(()=>requestAnimationFrame(()=>requestAnimationFrame(()=>done(true))));
        """, "args": []})
        app.check_errors()
        png = base64.b64decode(app.call(app.session + "/screenshot"), validate=True)
        if app.evaluate("return [innerWidth,innerHeight,devicePixelRatio]") != [*size, 1]:
            raise Setup("scale")
        actual = rgb(png, size)
        geometry = app.evaluate((HERE / "geometry.js").read_text(), name)
        if self.output and (not self.selected or name in self.selected):
            (self.output / (name+".png")).write_bytes(png)
            print("Proposal", name, geometry["errors"], flush=True)
            return
        retain = not any("crop" in frame for frame in self.frames)
        self.frames.append(compare(name, size, actual, geometry, retain))

    def editor(self, app, home):
        viewport(app, DESKTOP)
        app.choose_theme("Dark")
        app.click("Workflows")
        folder = home / ".config/agent-graph/workflows"
        folder.mkdir(parents=True, exist_ok=True)
        file = "workflow-editor.workflow.json"
        (folder / file).write_bytes((Path("docs/design") / file).read_bytes())
        app.workflow_source(file)
        app.click("Load Workflow")
        app.expect("Issue to PR", "Edit Workflow")
        app.click("Edit Workflow")
        app.expect("Canvas", "Run tests")
        app.click_step("tests")
        self.capture(app, "edit", DESKTOP)

    async def watch(self, app, path):
        async def serve(ws):
            request = json.loads(await ws.recv())
            if request == {"op": "projects"}:
                await ws.send(json.dumps(dict(projects=[])))
            else:
                assert request == {"op":"watch","after":0}
                await ws.send(json.dumps(history()))
            await ws.wait_closed()

        async with unix_serve(serve, path=path, ping_interval=None, close_timeout=0.2):
            await asyncio.to_thread(app.launch)
            try:
                await asyncio.to_thread(app.expect, "Scale exercise")
                await asyncio.to_thread(self.live, app)
            finally:
                # Stop Watch before closing the socket server, including when
                # a measurement fails and the client would try to reconnect.
                await asyncio.to_thread(app.close)

    def live(self, app):
        viewport(app, DESKTOP)
        app.click("Scale exercise")
        app.expect("0 steps done")
        self.capture(app, "large", DESKTOP)
        app.click("Dashboard")
        app.choose_theme("Light")
        viewport(app, NARROW)
        app.click("Deployment")
        app.expect("Let Ship proceed?")
        field = app.element("//input[@name='decisionReason']")
        app.call(field + "/value", {"text":"Reviewed"})
        app.key(TAB)
        self.capture(app, "gate", NARROW)
        app.click("Dashboard")
        viewport(app, DESKTOP)
        app.click("Independent reviews")
        app.expect("Parallel review")
        self.capture(app, "reviews", DESKTOP)
        app.click("Dashboard")
        app.choose_theme("Dark")
        app.click("Prevent duplicate exports")
        app.expect("Run #184")
        self.capture(app, "failure", DESKTOP)
        app.click("Replay")
        app.click("Previous event")
        app.expect("2 / 3")
        self.capture(app, "replay", DESKTOP)
        app.click("Next event")
        app.expect("3 / 3", "Received 2")

    def finish(self):
        if not self.output:
            print("Visual", json.dumps(self.frames))
        if any(f["errors"] or f["changed"] for f in self.frames):
            sys.exit(1)
