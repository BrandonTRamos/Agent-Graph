"""Before/after checks in a freshly installed disposable guest. Never controls power."""
import json
import os
from pathlib import Path
import subprocess
import sys
import time

from desktop_driver import Desktop, eventually
from mcp_smoke import call


home = Path.home()
repo = home / "reboot-example"
checkpoint = home / "reboot-checkpoint"
empty = {"type": "object", "properties": {}}


def watch(token):
    return call(home, token, "watch", {"after": 0})


def before(app):
    repo.mkdir()
    folder = repo / ".agent-graph/workflows"
    folder.mkdir(parents=True)
    steps = [
        dict(id="implement", profile="developer", outputs=empty, next=[dict(to="review")],
             command=dict(argv=["sh", "-ec", "sleep 3; echo isolated > proof; git add proof; git commit -m proof"])),
        dict(id="review", approval="Review this commit", prompt="Review", result={},
             outputs=dict(type="object", properties=dict(valid=dict(type="boolean")), required=["valid"]),
             recovery=dict(invalidOutput=dict(maxRetries=1, delaySeconds=45, fallback="stop"))),
        dict(id="stop", result={}, outputs=empty),
    ]
    file = "reboot.workflow.json"
    (folder / file).write_text(json.dumps(dict(version=1, name="Recovery", inputs=empty, steps=steps, notifications=dict(thresholdSeconds=1))))
    for args in [["init", "-q", "-b", "main"], ["add", "."], ["commit", "-qm", "fixture"]]:
        subprocess.run(["git", "-C", repo, "-c", "user.name=Test", "-c",
                        "user.email=test@example.org", *args], check=True)

    def fill(name, text):
        field = app.element(f"//input[@name='{name}']")
        app.call(field + "/clear", {})
        app.call(field + "/value", {"text": text})

    app.click("Projects")
    app.expect("Register Project")
    fill("repository", str(repo))
    app.click("Register")
    app.expect("main", str(repo), "1 workflow file")

    app.click("Workflows")
    app.workflow_action(repo.name, file)
    app.expect("Recovery", "Start Workflow")
    app.click("Trust and grants")
    app.expect("No agent grants")
    fill("agentLabel", "Observer")
    app.click("Grant access")
    app.expect("Copy this credential now")
    token = app.evaluate("return document.querySelector('.workflow-access input[readonly]').value")
    app.click("Trust and grants")
    app.click("Start Workflow")
    app.expect("Approve this Workflow?")
    fill("decisionReason", "Disposable project")
    app.click("Approve and start")
    app.expect("Run #1", "Running", "Implement")
    app.close()
    # No client is connected while the service advances to the gate.
    # Proof is created inside the private Workspace with all clients closed.
    proof = eventually(lambda: next((home / ".local/state/agent-graph/workspaces").glob("run-*/proof"), None), seconds=20)
    assert proof.read_text()=="isolated\n" and not (repo / "proof").exists()
    first = eventually(lambda: next((r for r in watch(token)["runs"] if r["status"]!="running"),None))
    assert any(e["kind"]=="thresholdExceeded" for e in watch(token)["events"])
    assert first["id"] == 1 and first["authorization"]["pending"]["kind"] == "gate"
    assert first["steps"][0]["attempts"][0]["status"] == "succeeded"
    app.launch()
    app.expect("Connected", "Recovery")
    app.click_xpath("//button[@title='Notifications']")
    app.expect("Run duration threshold reached.")
    app.click("Close notifications")
    app.expect("Waiting for your decision: Let Review proceed?")
    app.click("Recovery")
    app.expect("Run #1", "Review this commit", "Let Review proceed?")
    fill("decisionReason", "Retry fixture")
    app.click("Approve and continue")
    app.expect("Retry scheduled")
    app.click("Dashboard")
    app.click("Workflows")
    app.workflow_action(repo.name, file)
    app.expect("Recovery", "Start Workflow")
    app.click("Start Workflow")
    app.expect("Run #2", "Review this commit", "Let Review proceed?")
    app.close()
    frame = watch(token)
    runs = {r["id"]: r for r in frame["runs"]}
    deadline = runs[1]["steps"][1]["attempts"][0]["recovery"]["retryAt"]
    assert deadline > time.time()*1000
    assert runs[2]["authorization"]["pending"]["kind"] == "gate"
    with checkpoint.open("x") as output:
        json.dump([token, frame, Path("/proc/sys/kernel/random/boot_id").read_text()], output)
    print("Run 1 retry due", deadline, "Run 2 pending gate", flush=True)


def after(app):
    token, frame, boot = json.loads(checkpoint.read_text())
    assert Path("/proc/sys/kernel/random/boot_id").read_text() != boot
    previous = {r["id"]: r for r in frame["runs"]}
    original = previous[1]["steps"][1]["attempts"][0]
    deadline = original["recovery"]["retryAt"]

    def recovered():
        current = watch(token)
        runs = {r["id"]: r for r in current["runs"]}
        assert runs[2] == previous[2]
        assert current["events"][:len(frame["events"])] == frame["events"]
        assert runs[1]["steps"][0] == previous[1]["steps"][0]
        if runs[1]["authorization"].get("pending"):
            return runs[1]

    run = eventually(recovered, seconds=60)
    assert run["authorization"]["pending"]["kind"] == "gate"
    assert run["steps"][1]["attempts"][0] == original
    events = watch(token)["events"][len(frame["events"]):]
    requested, = [e for e in events if e["kind"] == "approvalRequested" and e["runId"] == 1]
    assert requested["decision"] == run["authorization"]["pending"]["id"]
    assert requested["at"] >= deadline
    print("Retry gate after deadline (ms)", requested["at"] - deadline)
    app.click("Run tab #1")
    app.expect("Let Review proceed?", "Review this commit")
    app.close()
    checkpoint.unlink()
    print("Distinct boot, history preserved, both gates pending after retry", deadline)


if __name__ == "__main__":
    if os.environ.get("AGENT_GRAPH_DISPOSABLE_GUEST") != "1":
        raise SystemExit("Only run in a disposable guest")
    os.umask(0o077)
    exercise = {"before": before, "after": after}[sys.argv[1]]
    driver = subprocess.Popen(["WebKitWebDriver", "--port=9515"])
    try:
        app = Desktop(9515, home / ".local/bin/agent-graph")
        app.launch()
        app.expect("Connected")
        exercise(app)
    finally:
        driver.terminate()
        driver.wait(timeout=5)
