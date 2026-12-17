"""Exercise trust, agent access and a protected Step through the installed desktop."""
import json


def check_approvals(app, home):
    folder = home / ".config/agent-graph/workflows"
    schema = {"type": "object", "properties": {}}
    prompt = folder / "ship.md"
    prompt.write_text("First build")
    workflow = {
        "version": 1, "name": "Deployment", "inputs": schema,
        "steps": [{"id": "ship", "promptFile": "ship.md", "approval": "Deploy build", "outputs": schema, "result": {}}],
    }
    (folder / "ship.workflow.json").write_text(json.dumps(workflow))

    def fill(name, text):
        field = app.element(f"//input[@name='{name}']")
        app.call(field + "/clear", {})
        app.call(field + "/value", {"text": text})

    app.click("Dashboard")
    app.click("Open Workflow")
    app.click("Change Workflow")
    app.call(app.element("//dialog//option[@value='global']") + "/click", {})
    fill("file", "ship.workflow.json")
    app.click("Load Workflow")
    app.expect("Deployment", "Trust and grants")
    app.click("Trust and grants")
    app.expect("No agent grants")
    app.call(app.element("//option[@value='trusted']") + "/click", {})
    app.click("Save trust")
    app.expect("Current trust · Trusted")
    fill("agentLabel", "Observer")
    app.click("Grant access")
    app.expect("Observer · Observe", "Copy this credential now")
    app.click("Revoke")
    app.expect("No agent grants")
    app.evaluate("document.querySelector('dialog.workflow').scrollTop = 0")
    app.click("Trust and grants")
    app.click("Start Workflow")
    app.expect("Human Approval Gate", "Deploy build")
    assert "Resume to allow" not in app.text()
    fill("decisionReason", "Wrong build")
    app.click("Reject")
    app.expect("Failed", "Rejected", "Wrong build")
    app.click("Retry")
    app.expect("Human Approval Gate")
    fill("decisionReason", "Verified")
    app.click("Approve")
    app.expect("Succeeded", "Verified")

    app.click("Dashboard")
    app.click("Open Workflow")
    app.click("Trust and grants")
    app.expect("Current trust · Trusted")
    app.click("Reimport Workflow")
    app.click("Confirm reimport")
    app.expect("Current trust · Approve on change")
    app.evaluate("document.querySelector('dialog.workflow').scrollTop = 0")
    app.click("Trust and grants")
    app.click("Start Workflow")
    app.expect("Execution changes", "First build")
    fill("decisionReason", "Accept import")
    app.click("Approve")
    app.expect("Human Approval Gate")
    fill("decisionReason", "Allow build")
    app.click("Approve")
    app.expect("Succeeded", "Allow build")
    prompt.write_text("Next build")
    app.click("Dashboard")
    app.click("Open Workflow")
    app.click("Start Workflow")
    app.expect("/files/ship.md", "− First build", "+ Next build")
    fill("decisionReason", "Changed instructions")
    app.click("Reject")
    app.expect("Failed", "Changed instructions")
