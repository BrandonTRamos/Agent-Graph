"""Author an inline Loop, inspect its passes and extend it via the installed client."""
import json


def exercise_composition(app, home):
    folder = home / ".config/agent-graph/workflows"
    empty = {"type": "object", "properties": {}}
    schema = {"type": "object", "properties": {"pass": {"type": "integer"}}, "required": ["pass"]}

    def fill(name, text):
        field = app.element(f"//input[@name='{name}']")
        app.call(field + "/clear", {})
        app.call(field + "/value", {"text": text})

    # Adding a Loop in the editor creates an inline body in the same file.
    app.click("Dashboard")
    app.click("Open Workflow")
    app.click("Change Workflow")
    app.call(app.element("//dialog//option[@value='global']") + "/click", {})
    fill("file", "repeat.workflow.json")
    app.click("New Workflow")
    app.click("Loop")
    app.click("Save")
    app.expect("Saved")
    saved = json.loads((folder / "repeat.workflow.json").read_text())
    assert len(saved["steps"][0]["loop"]["steps"]) == 1

    # The body routes back until the sixth pass, so the Loop pauses at its limit.
    repeat = {"name": "Repeat", "version": 1, "inputs": empty, "steps": [
        {"id": "repeat", "name": "Repeat check", "loop": {"maxIterations": 5, "steps": [
            {"id": "check", "name": "Check pass", "outputs": schema, "result": {"pass": "{{ loop.index }}"},
             "next": [{"to": "done", "when": {"ref": "loop.index", "equals": 6}}, {"to": "repeat"}]},
            {"id": "done", "name": "Finish", "outputs": empty, "result": {}}
        ]}}
    ]}
    (folder / "repeat.workflow.json").write_text(json.dumps(repeat))
    app.click("Reload")
    app.expect("Repeat")
    app.click("Test run")
    app.click("Start Workflow")
    app.expect("Review execution")
    fill("decisionReason", "Review the Workflow")
    app.click("Approve")
    app.expect("Loop limit reached", "The last pass asked for another.", "Extend Loop")
    app.click("Iterations")
    app.click("Iteration 2")
    app.expect("Iteration 2 of 5 · 3 remaining", "Attempt 1", "Pass routed back for another")
    fill("extensionReason", "One extra pass")
    app.click("Extend Loop")
    app.expect("Succeeded", "Iteration 6", "Iteration 2 of 5 · 3 remaining")
    app.click("Iteration 6")
    app.expect("Iteration 6 of 6 · 0 remaining", "Pass ended without routing back")
