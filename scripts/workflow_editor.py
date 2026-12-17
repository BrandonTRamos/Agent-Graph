"""Drive the installed visual editor and compare the shared Workflow file."""
import json


def exercise_editor(app, home):
    def fill(name, text):
        field = app.element(f"//dialog[@open]//*[@name='{name}']")
        app.call(field + "/clear", {})
        app.call(field + "/value", {"text": text})

    app.click("Open Workflow")
    app.click("Change Workflow")
    app.call(app.element("//dialog//option[@value='global']") + "/click", {})
    fill("file", "blank.workflow.json")
    app.click("New Workflow")
    app.expect("Add your first Step")
    fill("workflowName", "Decision")
    app.click("Data")
    fill("stepName", "Decide")
    app.click("Wait")
    app.click("Save")
    app.expect("Saved")
    path = home / ".config/agent-graph/workflows/blank.workflow.json"
    saved = json.loads(path.read_text())
    assert saved["name"] == "Decision"
    first, second = saved["steps"]
    assert first["name"] == "Decide"
    assert first["next"] == [{"to": second["id"]}]
    assert second["waitSeconds"] > 0
    assert first["position"]["y"] < second["position"]["y"]

    # File-authored settings, routing and layout must survive a visual edit.
    def click_label(name):
        app.call(app.element(f"//dialog//*[@aria-label='{name}']") + "/click", {})

    click_label("Close editor")
    app.click("Change Workflow")
    saved["layout"] = {"zoom": 1.25, "groups": ["checks"]}
    first["position"]["x"] = 48
    first["position"]["pin"] = True
    first["metadata"] = {"owner": "author"}
    first["next"][0].update(when={"ref": "inputs.issue", "exists": True}, metadata={"link": 1})
    saved["inputs"]["properties"]["issue"] = {"type": "integer", "minimum": 1}
    saved["inputs"]["required"] = ["issue"]
    first["promptFile"] = "shared.md"
    (path.parent / "shared.md").write_text("Read {{ inputs.issue }}.")
    path.write_text(json.dumps(saved))
    app.click("Load Workflow")
    app.expect("Edit Workflow")
    app.click("Edit Workflow")
    app.expect("Decide")
    click_label("Step step1")
    fill("stepName", "Check")
    app.click("Save")
    app.expect("Saved")
    first["name"] = "Check"
    assert json.loads(path.read_text()) == saved

    fill("stepName", "Draft")
    saved["name"] = "Another editor"
    path.write_text(json.dumps(saved))
    app.expect("Changed on disk")
    app.click("Save")
    app.expect("revision changed")
    assert json.loads(path.read_text()) == saved
    app.click("Reload")
    app.click("Discard and reload")
    app.expect("Another editor")
