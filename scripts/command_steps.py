"""Exercise Command configuration and retained evidence on the registered project."""
import json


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
    fill("commandArgument2", 'echo "$MODE"; echo diagnostic >&2')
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
    app.click("Start Workflow")
    app.expect("Review execution")
    app.call(app.element("//input[@name='decisionReason']") + "/value", {"text": "Disposable command"})
    app.click("Approve")
    app.expect("Succeeded", "stdout", "verified", "stderr", "diagnostic", "Exit code 0")
    app.click("Details")
    app.expect("developer", "Allowed resources", "network", "false", "gcc")
    app.click("Data")
    app.expect("durationMs", "timedOut", "verified", "diagnostic")
