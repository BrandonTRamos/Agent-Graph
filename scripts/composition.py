"""Author a bounded Subworkflow, inspect history and extend via the installed client."""
import json


def exercise_composition(app, home):
    folder = home / ".config/agent-graph/workflows"
    empty = {"type": "object", "properties": {}}
    schema = {"type": "object", "properties": {"pass": {"type": "integer"}}, "required": ["pass"]}
    child = {"name": "Check", "version": 1, "inputs": empty, "steps": [
        {"id": "check", "outputs": schema, "result": {"pass": "{{ loop.index }}"}}
    ], "outputs": schema, "result": {"pass": "{{ steps.check.outputs.pass }}"}}
    (folder / "check.workflow.json").write_text(json.dumps(child))

    def fill(name, text):
        field = app.element(f"//input[@name='{name}']")
        app.call(field + "/clear", {})
        app.call(field + "/value", {"text": text})

    app.click("Dashboard")
    app.click("Open Workflow")
    app.click("Change Workflow")
    app.call(app.element("//dialog//option[@value='global']") + "/click", {})
    fill("file", "repeat.workflow.json")
    app.click("New Workflow")
    app.click("Loop")
    fill("childFile", "check.workflow.json")
    app.click("Load contract")
    app.expect("pass", "integer")
    fill("untilValue", "6")
    app.click("Save")
    app.expect("Saved")
    saved = json.loads((folder / "repeat.workflow.json").read_text())
    assert saved["steps"][0]["loop"]["until"] == {"ref": "loop.index", "equals": 6}
    app.click("Test run")
    app.click("Start Workflow")
    app.expect("Review execution")
    fill("decisionReason", "Review parent")
    app.click("Approve")
    app.expect("Review execution", "Iteration 1", "check.workflow.json")
    fill("decisionReason", "Review child")
    app.click("Approve")
    app.expect("Loop limit reached", "Extend Loop")
    app.click("Iterations")
    app.click("Iteration 2")
    raw_outputs = "//div[h3='Returned outputs']/button[normalize-space(.)='Raw JSON']"
    app.click_xpath(raw_outputs)
    app.expect('"pass": 2', 'Iteration 2 of 5 · 3 remaining', 'Attempt 1', 'Stopping condition unmet')
    fill("extensionReason", "One extra pass")
    app.click("Extend Loop")
    app.expect("Succeeded", "Iteration 6", '"pass": 2', "Iteration 2 of 5 · 3 remaining")
    app.click("Iteration 6")
    app.click_xpath(raw_outputs)
    app.expect('"pass": 6', "Iteration 6 of 6 · 0 remaining", "Stopping condition met")
