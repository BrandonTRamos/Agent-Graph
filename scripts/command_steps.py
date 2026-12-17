"""Exercise Command configuration and retained evidence on the registered project."""
import json
from mcp_smoke import call
from pathlib import Path


def exercise_commands(app, home):
    def fill(name, text):
        field = app.element(f"//dialog[@open]//*[@name='{name}']")
        app.evaluate("document.getElementsByName(arguments[0])[0].scrollIntoView({block: 'center'})", name)
        app.call(field + "/clear", {})
        app.call(field + "/value", {"text": text})

    app.click("Dashboard")
    app.click("Open Workflow")
    app.click("Change Workflow")
    app.call(app.element("//dialog//option[@value='project']") + "/click", {})
    repo = home / "example"
    fill("project", str(repo))
    fill("file", "commands.workflow.json")
    app.click("New Workflow")
    app.click("Command")
    app.expect("Execution Profile", "Working directory", "Timeout", "ENVIRONMENT")
    app.call(app.element("//select[@name='commandProfile']/option[@value='developer']") + "/click", {})
    fill("commandArgument2", 'echo "$MODE"; echo diagnostic >&2; echo Bea""rer planted""-canary')
    fill("commandTimeout", "6")
    app.click("Add variable")
    fill("variableName0", "MODE")
    fill("variableValue0", "verified")
    app.click("Save")
    app.expect("Saved")
    step = json.loads((repo / ".agent-graph/workflows/commands.workflow.json").read_text())["steps"][0]
    assert step["profile"] == "developer"
    assert step["command"]["environment"] == {"MODE": "verified"}
    assert step["command"]["timeoutSeconds"] == 6
    app.click("Test run")
    app.click("Trust and grants")
    app.expect("No agent grants")
    fill("agentLabel", "Command-observer")
    app.click("Grant access")
    app.expect("Copy this credential now")
    token = app.evaluate("return document.querySelector('.workflow-access input[readonly]').value")
    app.click("Trust and grants")
    app.click("Start Workflow")
    app.expect("Review execution")
    app.call(app.element("//input[@name='decisionReason']") + "/value", {"text": "Disposable command"})
    app.click("Approve")
    app.expect("Succeeded", "stdout", "verified", "stderr", "diagnostic", "Exit code 0")
    app.expect("[Redacted]")
    assert "planted-canary" not in app.text()
    observation = call(home, token, "watch", {"after": 0})
    assert "planted-canary" not in json.dumps(observation)
    assert observation["runs"][0]["steps"][0]["attempts"][0]["outputs"]["stdout"] == "verified\n[Redacted]\n"
    app.click("Details")
    app.expect("developer", "Allowed resources", "Network", "false", "gcc")
    app.click("Data")
    app.expect("Duration ms", "Timed out", "verified", "diagnostic")

    # Reuse the editor-authored command as a Loop body and inspect its history.
    folder = repo / ".agent-graph/workflows"
    empty = {"type": "object", "properties": {}}
    outputs = {"type": "object", "properties": {"log": {"type": "string"}}, "required": ["log"]}
    body = {"name": "Build", "version": 1, "inputs": empty, "steps": [step],
            "outputs": outputs, "result": {"log": "{{ steps." + step["id"] + ".outputs.stdout }}"}}
    (folder / "body.workflow.json").write_text(json.dumps(body))
    loop = {"id": "repeat", "outputs": outputs, "loop": {"until": {"ref": "loop.index", "equals": 2}},
            "subworkflow": {"file": "body.workflow.json", "scope": "project", "inputs": {}}}
    parent = {"name": "Repeated build", "version": 1, "inputs": empty, "steps": [loop]}
    (folder / "repeat.workflow.json").write_text(json.dumps(parent))
    app.click("Dashboard")
    app.click("Open Workflow")
    app.click("Change Workflow")
    fill("file", "repeat.workflow.json")
    app.click("Load Workflow")
    app.expect("Repeated build")
    app.click("Start Workflow")
    app.expect("Review execution")
    for reason in ["Approve parent", "Approve nested command"]:
        app.call(app.element("//input[@name='decisionReason']") + "/value", {"text": reason})
        app.click("Approve")
        if reason == "Approve parent":
            app.expect("Review execution", "Iteration 1", "body.workflow.json")
    app.expect("Succeeded", "Iteration 2 · Stopping condition met")
    assert "planted-canary" not in app.text()
    app.click("Iterations")
    app.click("Iteration 1")
    app.expect("Stopping condition unmet", "verified", "[Redacted]")
    app.click("Iteration 2")
    app.click("Inspect in graph →")
    app.expect("Pass 2 · Succeeded", step["id"], "Exit code 0", "verified", "diagnostic")
    assert "planted-canary" not in app.text()

    # Inspect a completed recovery through both installed clients.
    review = {"id": "review", "prompt": "Review", "result": {}, "outputs": outputs,
              "recovery": {"invalidOutput": {"maxRetries": 1, "delaySeconds": 1, "fallback": "stop"}}}
    recovery = {"version": 1, "name": "Correction", "inputs": empty,
                "steps": [review, {"id": "stop", "result": {}, "outputs": empty}]}
    (folder / "correction.workflow.json").write_text(json.dumps(recovery))
    app.click("Dashboard")
    app.click("Open Workflow")
    app.click("Change Workflow")
    fill("file", "correction.workflow.json")
    app.click("Load Workflow")
    app.expect("Correction")
    app.click("Trust and grants")
    app.expect("No agent grants")
    fill("agentLabel", "Recovery-observer")
    app.click("Grant access")
    app.expect("Copy this credential now")
    token = app.evaluate("return document.querySelector('.workflow-access input[readonly]').value")
    app.click("Trust and grants")
    app.click("Start Workflow")
    app.expect("Review execution")
    app.call(app.element("//input[@name='decisionReason']") + "/value", {"text": "Exercise recovery"})
    app.click("Approve")
    app.expect("Attempt 2", "Continue to stop")
    app.click("Attempt 1")
    app.expect("Request a corrected result", "Retry scheduled", "invalidOutput")
    observation = call(home, token, "watch", {"after": 0})
    attempts = observation["runs"][0]["steps"][0]["attempts"]
    assert attempts[0]["recovery"]["retryAt"] <= attempts[1]["startedAt"]
    assert attempts[1]["recovery"]["fallback"] == "stop"

    # Use the installed adapter's public Watch history as the Replay cursor.
    run = observation["runs"][0]
    events = [e for e in observation["events"] if e["runId"] == run["id"]]
    scheduled = next(i for i, e in enumerate(events) if e["kind"] == "retryScheduled")
    failed = next(i for i, e in enumerate(events) if e["kind"] == "stepFailed")
    retry_at = events[scheduled]["recovery"]["retryAt"]
    assert retry_at == events[scheduled]["at"] + 1000

    def check_retry():
        app.expect("Request a corrected result", "Retry scheduled for", "invalidOutput")
        assert app.evaluate("""
            const pane = document.querySelector('aside .identity');
            return pane.querySelector('button[aria-pressed=true]').innerText === 'Attempt 1' &&
                pane.innerText.includes('Failed') && pane.innerText.includes(arguments[0]) &&
                [...pane.querySelectorAll('time')].some(t => Date.parse(t.dateTime) === arguments[1]);
        """, attempts[0]["error"], retry_at), app.text()
        assert "Continue to stop" not in app.text()

    check_retry()
    app.click("Replay")
    for _ in events[scheduled + 1:]:
        app.click("Previous event")
    check_retry()
    assert "Attempt 2" not in app.text()
    assert not app.evaluate("""
        return [...document.querySelectorAll('button:enabled')].some(b =>
            b.getClientRects().length && ['Pause', 'Cancel', 'Retry', 'Approve', 'Resume', 'Edit'].includes(b.innerText.trim()))
    """)
    app.click("Previous event")
    assert "Request a corrected result" not in app.text() and attempts[0]["error"] not in app.text()
    for _ in events[scheduled:failed + 1]:
        app.click("Next event")
    app.expect("Attempt 2", "Continue to stop", attempts[1]["error"])
    assert "Retry scheduled" not in app.text()
    app.click("Attempt 1")
    check_retry()
    app.click("Live")


def disconnected_implementation(app, home):
    """Release a real writer only after the last client exits."""
    from desktop_driver import eventually

    repo = home / "example"
    folder = repo / ".agent-graph/workflows"
    definition = json.loads((folder / "commands.workflow.json").read_text())
    definition["name"] = "Disconnected implementation"
    command = definition["steps"][0]["command"]
    command["timeoutSeconds"] = 30
    command["argv"][2] = (
        "echo started; while ! test -f proceed; do sleep 0.1; done; "
        "echo fixed > result; echo implemented"
    )
    file = "disconnected.workflow.json"
    (folder / file).write_text(json.dumps(definition))

    def fill(name, value):
        app.evaluate("document.getElementsByName(arguments[0])[0].scrollIntoView({block: 'center'})", name)
        field = app.element(f"//input[@name='{name}']")
        app.call(field + "/clear", {})
        app.call(field + "/value", {"text": value})

    app.click("Open Workflow")
    app.call(app.element("//dialog//option[@value='project']") + "/click", {})
    fill("project", str(repo))
    fill("file", file)
    app.click("Load Workflow")
    app.click("Trust and grants")
    app.expect("No agent grants")
    fill("agentLabel", "Observer")
    app.click("Grant access")
    app.expect("Copy this credential now")
    token = app.evaluate("return document.querySelector('.workflow-access input[readonly]').value")
    app.click("Trust and grants")
    app.click("Start Workflow")
    app.expect("Review execution", "Execution changes", "disconnected.workflow.json")
    fill("decisionReason", "Disposable writer")
    app.click("Approve")
    app.expect("Running", "stdout", "started")
    first = call(home, token, "watch", {"after": 0})
    run, = first["runs"]
    assert run["status"] == "running"
    workspace = Path(run["workspace"]["path"])
    assert workspace != repo and not (workspace / "result").exists()
    app.close()
    (workspace / "proceed").touch()
    eventually(lambda: (workspace / "result").exists())
    assert not (repo / "result").exists()
    app.launch()
    app.expect("Connected", "Disconnected implementation")
    app.click("Disconnected implementation")
    app.expect(f"Run #{run['id']}", "Succeeded", "implemented", "Attempt 1")
    final = call(home, token, "watch", {"after": 0})
    assert final["events"][:len(first["events"])] == first["events"]
    completed, = final["runs"]
    assert completed["id"] == run["id"] and completed["status"] == "succeeded"
    attempt, = completed["steps"][0]["attempts"]
    assert attempt["outputs"]["stdout"] == "started\nimplemented\n"
