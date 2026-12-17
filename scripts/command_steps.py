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
