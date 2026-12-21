"""Drive a generated input form against a real Global Workflow."""
import json


def exercise_workflow_form(app, home):
    folder = home / ".config/agent-graph/workflows"
    folder.mkdir(parents=True, exist_ok=True)
    fields = {
        "issue": {"type": "integer", "title": "Issue number", "minimum": 1, "const": 42},
        "publish": {"type": "boolean", "title": "Publish now", "const": False},
        "tags": {"type": "array", "items": {"type": "string"}, "const": ["release"]},
    }
    schema = {"type": "object", "properties": fields, "required": list(fields)}
    workflow = {
        "version": 1, "name": "Release checklist", "inputs": schema,
        "steps": [{
            "id": "prepare", "outputs": schema,
            "result": {k: "{{ inputs." + k + " }}" for k in fields},
        }],
    }
    (folder / "release.workflow.json").write_text(json.dumps(workflow))

    def fill(name, text):
        field = app.element(f"//*[@name='{name}']")
        app.call(field + "/value", {"text": text})

    app.click("Workflows")
    app.workflow_action("Global", "release.workflow.json")
    app.expect("Release checklist", "Issue number", "Publish now")
    fill("issue", "42")
    app.call(app.element("//select[@name='publish']/option[@value='false']") + "/click", {})
    fill("tags", "invalid")
    app.click("Start Workflow")
    app.expect("tags must be valid JSON")
    app.call(app.element("//textarea[@name='tags']") + "/clear", {})
    fill("tags", '["release"]')
    app.click("Start Workflow")
    app.expect("Approve this Workflow?", "Release checklist is paused until you decide.")
    app.click_xpath("//section[@class='approval']//summary")
    app.expect("Approve on change", "release.workflow.json")
    app.click("Workflows")
    app.click("Dashboard")
    app.expect("Waiting for your decision: Approve this Workflow?")
    app.click("Release checklist")
    app.expect("first revision", "Reason (required)")
    app.click_xpath("//section[@class='approval']//summary")
    app.expect("prepare")
    fill("decisionReason", "Release inputs checked")
    app.click("Approve and start")
    app.expect("Run #3", "Succeeded", "Release checklist")

    # Edits load the latest file. Live and Replay keep using the original graph.
    workflow["steps"][0]["name"] = "New preparation"
    (folder / "release.workflow.json").write_text(json.dumps(workflow))
    assert app.evaluate("return !!document.querySelector('button[aria-label=Edit]')"), "Missing Edit"
    app.click("Edit")
    app.expect("New preparation", "Canvas", "Save")
    app.click("Close editor")
    app.expect("Run #3", "Prepare")
    app.click("Replay")
    app.expect("Succeeded", "Prepare")
    assert "New preparation" not in app.text()
    app.click("Data")
    app.expect("release", "42")
    app.click("Live")
