"""Save a GitHub Step on desktop and verify scoped MCP access without network."""
from mcp_smoke import call


def exercise_github(app, home):
    def fill(name, value):
        field = app.element(f"//dialog[@open]//*[@name='{name}']")
        app.call(field + "/clear", {})
        app.call(field + "/value", {"text": value})

    app.click("Dashboard")
    app.click("Open Workflow")
    app.click("Change Workflow")
    app.call(app.element("//dialog//option[@value='project']") + "/click", {})
    source = {"project": str(home / "example"), "file": "delivery.workflow.json"}
    fill("project", source["project"])
    fill("file", source["file"])
    app.click("New Workflow")
    app.click("GitHub")
    app.expect("GitHub operation", "Repository")
    fill("githubRepository", "test/demo")
    app.click("Save")
    app.expect("Saved")
    app.click("Test run")
    app.click("Trust and grants")
    app.expect("No agent grants")
    fill("agentLabel", "Delivery")
    app.call(app.element("//input[@name='author']") + "/click", {})
    app.click("Grant access")
    app.expect("Copy this credential now")
    token = app.evaluate("return document.querySelector('.workflow-access input[readonly]').value")
    definition = call(home, token, "loadWorkflow", {"source": source})["definition"]
    assert definition["steps"][0]["github"] == {"action": "readiness", "repository": "test/demo"}
    app.click("Trust and grants")
    app.click("Start Workflow")
    app.expect("Review execution")
    app.call(app.element("//input[@name='decisionReason']") + "/value", {"text": "Verify missing access"})
    app.click("Approve")
    app.expect("Failed", "github.json")
    run = call(home, token, "watch", {"after": 0})["runs"][0]
    assert "github.json" in run["steps"][0]["attempts"][0]["error"]
