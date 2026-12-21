"""Drive the installed visual editor and compare the shared Workflow file."""
import json
from pathlib import Path


def exercise_editor(app, home):
    def fill(name, text):
        field = app.element(f"//dialog[@open]//*[@name='{name}']")
        app.call(field + "/clear", {})
        app.call(field + "/value", {"text": text})

    app.click("Workflows")
    app.new_workflow("blank.workflow.json")
    app.expect("Add step", "Manual start")
    app.click("Agent")
    app.expect("Reasoning effort", "Agent Session", "Execution Profile", "Install standalone Codex")
    for provider, label in [("claude", "Claude Code"), ("agy", "Google Antigravity CLI")]:
        option = app.element(f"//dialog//option[@value='{provider}']")
        assert app.call(option + "/text") == label
        app.call(option + "/click", {})
        app.expect(f"Install standalone {provider}", "No mid-turn redirect")
    app.click("Remove Step")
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
    # The canvas lays itself out; the editor writes no geometry.
    assert "position" not in first and "layout" not in saved

    # File-authored settings, routing and legacy layout fields must survive
    # a visual edit even though the canvas ignores them.
    def change_workflow():
        app.click("Change Workflow")
        # The registered example arrives via IPC and inserts a select above
        # the source controls. Let it finish moving the Load button first.
        app.expect("Saved project workflows")
        assert app.evaluate("""
            return [...document.querySelectorAll('dialog[open] option')].some(
                o => o.text === 'example · review.workflow.json')
        """)

    def click_label(name):
        app.click_xpath(f"//dialog[@open]//*[@aria-label='{name}']")

    click_label("Close editor")
    change_workflow()
    saved["layout"] = {"zoom": 1.25, "groups": ["checks"]}
    first["position"] = {"x": 48, "y": 0, "pin": True}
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
    app.click_step("step1")
    app.click("Load Prompt and check impact")
    app.expect("Affected Workflows", "blank.workflow.json")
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
    print("Journey conflict", flush=True)

    fill("promptFile", "../escape.md")
    app.click("Validate")
    app.expect("step1.promptFile", "relative path")
    assert app.evaluate("""
        const alert = document.querySelector('.ed-foot [role=alert]');
        if (!alert?.innerText.includes("relative path")) return false;
        const box = alert.getBoundingClientRect();
        return box.top >= 0 && box.bottom <= innerHeight &&
          alert.contains(document.elementFromPoint(box.x+box.width/2, box.y+box.height/2));
    """)
    assert json.loads(path.read_text()) == saved
    fill("promptFile", "shared.md")
    app.click("Outputs")
    fill("fieldName", "ticket")
    app.call(app.element("//select[@name='fieldType']/option[@value='integer']") + "/click", {})
    app.click("Add output")
    app.click("Inputs")
    click_label("Choose ticket variable")
    app.click("inputs.issue integer")
    app.click_step("step2")
    fill("prompt", "Read {{ steps.missing }}")
    app.click("Validate")
    app.expect("step2.prompt", "steps.missing")
    fill("prompt", "Read {{ steps.step1")
    app.click("steps.step1.outputs.ticket integer")
    app.click("Validate")
    app.expect("Graph valid")
    app.click("Save")
    app.expect("Saved")
    updated = json.loads(path.read_text())
    assert updated["steps"][0]["result"] == {"ticket": "{{ inputs.issue }}"}
    assert updated["steps"][1]["prompt"] == "Read {{ steps.step1.outputs.ticket }}"

    # Change an existence guard into a typed condition, then add a default
    # route with the canvas handles. Preserve connection metadata.
    app.click_step("step1")
    app.click("Routes")
    app.call(app.element("//select[@name='condition-0']/option[@value='equals']") + "/click", {})
    fill("equals-0", "42")
    app.click("Workflow")
    app.click("Data")
    app.click("Validate")
    app.expect('Step "step3".next: cycle or unreachable Step')
    click_label("Connect from step1")
    click_label("Connect to step3")
    app.click("Save")
    app.expect("Saved")
    graph = json.loads(path.read_text())
    assert graph["steps"][0]["next"] == [
        {"to": "step2", "metadata": {"link": 1}, "when": {"ref": "inputs.issue", "equals": 42}},
        {"to": "step3"},
    ]

    # Cards do not move. Dragging one leaves the draft unchanged and the
    # file, including its legacy position and layout, as saved.
    card = app.element("//dialog//*[@data-card='step1']/button[contains(@class,'cv-body')]").split("/")[-1]
    origin = {"element-6066-11e4-a52e-4f735466cecf": card}
    app.call(app.session + "/actions", {"actions": [{
        "type": "pointer", "id": "mouse", "parameters": {"pointerType": "mouse"},
        "actions": [
            {"type": "pointerMove", "origin": origin, "x": 0, "y": 0},
            {"type": "pointerDown", "button": 0},
            {"type": "pointerMove", "origin": "pointer", "duration": 100, "x": 8, "y": 0},
            {"type": "pointerMove", "origin": "pointer", "duration": 200, "x": 60, "y": 0},
            {"type": "pointerUp", "button": 0},
        ],
    }]})
    assert "Unsaved changes" not in app.text()
    assert json.loads(path.read_text()) == graph
    assert graph["steps"][0]["position"]["pin"]
    assert graph["layout"]["groups"] == ["checks"]
    print("Journey connect", flush=True)

    click_label("Close editor")
    change_workflow()
    # A Step without a result mapping (parallel execution) must also
    # round-trip, including the collection schema and milestone rules.
    parallel = Path("examples/parallel.workflow.json")
    copy = path.parent / parallel.name
    copy.write_bytes(parallel.read_bytes())
    fill("file", parallel.name)
    app.click("Load Workflow")
    app.click("Edit Workflow")
    app.expect("Parallel delivery simulation")
    app.click_step("delivery")
    app.expect("Parallel Step", "Step name")
    fill("stepName", "Ship")
    app.click("Save")
    app.expect("Saved")
    expected = json.loads(parallel.read_text())
    expected["steps"][0]["name"] = "Ship"
    assert json.loads(copy.read_text()) == expected
    click_label("Close editor")
    change_workflow()

    # Reopen the Project example before starting from the editor.
    project = home / "editor-project"
    folder = project / ".agent-graph/workflows"
    folder.mkdir(parents=True)
    example = Path("examples/review.workflow.json")
    scoped = folder / example.name
    scoped.write_bytes(example.read_bytes())
    app.call(app.element("//dialog//option[@value='project']") + "/click", {})
    fill("project", str(project))
    fill("file", example.name)
    app.click("Load Workflow")
    app.click("Edit Workflow")
    app.expect("Review decision")
    app.click("JSON")
    app.expect('"steps"')
    app.click("Canvas")
    fill("workflowName", "Scoped decision")
    app.click("Save")
    app.expect("Saved")
    assert json.loads(scoped.read_text()) == {**json.loads(example.read_text()), "name": "Scoped decision"}
    click_label("Close editor")
    change_workflow()
    app.click("Load Workflow")
    app.click("Edit Workflow")
    app.expect("Scoped decision")
    app.click("Test run")
    app.expect("Issue number", "Approved", "Start Workflow")
    fill("issue", "9")
    app.call(app.element("//select[@name='approved']/option[@value='true']") + "/click", {})
    app.click("Start Workflow")
    app.expect("Scoped decision", "Paused", "Approve this Workflow?", "first revision",
               "Waiting for human approval")
    app.click_xpath("//section[@class='approval']//summary")
    app.expect("Approve on change", str(project), example.name)
    assert "Route selected" not in app.text()
    reason = app.element("//input[@name='decisionReason']")
    app.call(reason + "/value", {"text": "Reviewed saved graph"})
    app.click("Approve and start")
    app.expect("Scoped decision", "Reviewed saved graph", "Route selected", "→ ready", "Succeeded")
