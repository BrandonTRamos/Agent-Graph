"""Drive the installed visual editor and compare the shared Workflow file."""
import json
from pathlib import Path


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

    fill("promptFile", "../escape.md")
    app.click("Validate")
    app.expect("step1.promptFile", "relative path")
    assert json.loads(path.read_text()) == saved
    fill("promptFile", "shared.md")
    app.click("Outputs")
    fill("fieldName", "ticket")
    app.call(app.element("//select[@name='fieldType']/option[@value='integer']") + "/click", {})
    app.click("Add output")
    app.click("Inputs")
    click_label("Choose ticket variable")
    app.click("inputs.issue integer")
    click_label("Step step2")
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
    click_label("Step step1")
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

    # Dragging changes only geometry. A collapsed group keeps both Steps
    # and the original route, even when the Workflow is reopened.
    card = app.element("//dialog//*[@aria-label='Step step1']").split("/")[-1]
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
    click_label("Step step1")
    app.click("Setup")
    fill("group", "Checks")
    click_label("Step step2")
    fill("group", "Checks")
    app.click("Collapse Checks")
    app.click("Save")
    app.expect("Saved")
    grouped = json.loads(path.read_text())
    assert grouped["steps"][0]["position"]["x"] > 48, grouped
    assert grouped["steps"][0]["position"]["pin"]
    assert grouped["steps"][0]["next"] == graph["steps"][0]["next"]
    assert grouped["layout"]["groups"] == ["checks"]
    click_label("Close editor")
    app.click("Change Workflow")
    app.click("Load Workflow")
    app.click("Edit Workflow")
    app.click("Expand Checks")
    app.expect("Check", "Wait")

    click_label("Close editor")
    app.click("Discard and close")
    app.click("Change Workflow")
    # A Step without a result mapping (parallel execution) must also
    # round-trip, including the collection schema and milestone rules.
    parallel = Path("examples/parallel.workflow.json")
    copy = path.parent / parallel.name
    copy.write_bytes(parallel.read_bytes())
    fill("file", parallel.name)
    app.click("Load Workflow")
    app.click("Edit Workflow")
    app.expect("Parallel delivery simulation")
    click_label("Step delivery")
    app.expect("Parallel Step", "Step name")
    fill("stepName", "Ship")
    app.click("Save")
    app.expect("Saved")
    expected = json.loads(parallel.read_text())
    expected["steps"][0]["name"] = "Ship"
    assert json.loads(copy.read_text()) == expected
    click_label("Close editor")
    app.click("Change Workflow")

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
    app.click("Arrange Steps")
    app.click("JSON")
    app.expect('"position"')
    app.click("Canvas")
    app.click("Undo")
    fill("workflowName", "Scoped decision")
    app.click("Save")
    app.expect("Saved")
    assert json.loads(scoped.read_text()) == {**json.loads(example.read_text()), "name": "Scoped decision"}
    click_label("Close editor")
    app.click("Change Workflow")
    app.click("Load Workflow")
    app.click("Edit Workflow")
    app.expect("Scoped decision")
    app.click("Test run")
    app.expect("Issue number", "Approved", "Start Workflow")
    fill("issue", "9")
    app.call(app.element("//select[@name='approved']/option[@value='true']") + "/click", {})
    app.click("Start Workflow")
    app.expect("Scoped decision", "Paused", "Review execution", "Approve on change",
               str(project), example.name, "Execution changes",
               "Waiting for human approval")
    assert "Route selected" not in app.text()
    reason = app.element("//input[@name='decisionReason']")
    app.call(reason + "/value", {"text": "Reviewed saved graph"})
    app.click("Approve")
    app.expect("Scoped decision", "Reviewed saved graph", "Route selected", "→ ready", "Succeeded")
