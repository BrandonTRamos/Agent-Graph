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
    app.click("Workflows")
    app.new_workflow("repeat.workflow.json")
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
    app.expect("Approve this Workflow?")
    fill("decisionReason", "Review the Workflow")
    app.click("Approve and start")
    app.expect("Loop limit reached", "The last pass asked for another.", "Extend Loop",
               "Repeat check · 5/5 · Paused")
    # A finished Step tells the route it took and what the Loop does at its limit.
    app.click("Check pass")
    app.expect("WHAT HAPPENS NEXT", "The Run pauses at the limit of 5 passes until you extend it or cancel",
               "No condition matched")
    # The tag opens the pass picker; the body cards follow the chosen pass.
    app.click_loop("repeat")
    assert app.names("[data-loop]") == ["Repeat check · 5/5 · Paused"], app.names("[data-loop]")
    app.click("Pass 2 · Routed back")
    app.expect("Repeat check · 5/5 · Pass 2 · Paused", "5 of 5 passes run · 0 left",
               "Pass routed back for another")
    fill("extensionReason", "One extra pass")
    app.click("Extend Loop")
    app.expect("Succeeded", "Pass 6 · Ended", "Repeat check · 6/6 · Pass 2")
    app.click("Pass 6 · Ended")
    app.expect("Repeat check · 6/6", "6 of", "Pass ended without routing back",
               "WHAT HAPPENS NEXT", "The Run ends")
    app.click("Check pass")
    app.expect("Went to Finish")
