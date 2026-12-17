"""Save a GitHub Step on desktop and verify scoped MCP access without network."""
import json
from pathlib import Path
from mcp_smoke import call


def exercise_github(app, home):
    def fill(name, value):
        app.evaluate("document.getElementsByName(arguments[0])[0].scrollIntoView({block: 'center'})", name)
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
    app.call(app.element("//option[@value='verifyDeployment']") + "/click", {})
    app.expect("mergeRevision", "environment", "timeoutSeconds", "readOnly")
    fill("github-mergeRevision", "c" * 40)
    fill("github-environment", "Test East")
    fill("github-timeoutSeconds", "60")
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
    assert definition["steps"][0]["github"] == {
        "action": "verifyDeployment", "repository": "test/demo", "mergeRevision": "c" * 40,
        "environment": "Test East", "timeoutSeconds": 60,
    }
    # Validate the entire example via MCP without starting any external operations.
    folder = home / "example/.agent-graph/workflows"
    for name in ("multi-agent-review.workflow.json", "repair-pass.workflow.json",
                 "repair-loop.workflow.json", "delivery-pass.workflow.json", "published-pull.ts"):
        (folder / name).write_bytes((Path("examples") / name).read_bytes())
    example = json.loads(Path("examples/issue-to-pr.workflow.json").read_text())
    assert call(home, token, "validateWorkflow", {"source": source, "definition": example})["valid"]
    app.click("Trust and grants")
    app.click("Start Workflow")
    app.expect("Review execution")
    app.call(app.element("//input[@name='decisionReason']") + "/value", {"text": "Verify missing access"})
    app.click("Approve")
    app.expect("Failed", "github.json")
    run = call(home, token, "watch", {"after": 0})["runs"][0]
    assert "github.json" in run["steps"][0]["attempts"][0]["error"]
