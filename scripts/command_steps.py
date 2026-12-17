"""Exercise Command configuration and retained evidence on the registered project."""
import json
from mcp_smoke import call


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
    app.expect("developer", "Allowed resources", "network", "false", "gcc")
    app.click("Data")
    app.expect("durationMs", "timedOut", "verified", "diagnostic")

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
    app.expect("Succeeded", "Iteration 2 · " + step["id"], "Exit code 0", "verified", "diagnostic")
    assert "planted-canary" not in app.text()
    app.click("Iterations")
    app.click("Iteration 1")
    app.expect("Stopping condition unmet", "verified", "[Redacted]")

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
