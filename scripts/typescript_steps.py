"""Exercise the TypeScript editor, installed runtime and captured evidence."""
import json


def exercise_typescript(app, home):
    def fill(name, text):
        field = app.element(f"//dialog[@open]//*[@name='{name}']")
        app.call(field + "/clear", {})
        app.call(field + "/value", {"text": text})

    folder = home / ".config/agent-graph/workflows"
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "double.ts").write_text("export default ({count}: {count:number}) => ({answer: count*2})")
    app.click("Dashboard")
    app.click("Open Workflow")
    app.click("Change Workflow")
    app.call(app.element("//dialog//option[@value='global']") + "/click", {})
    fill("file", "compute.workflow.json")
    app.click("New Workflow")
    app.click("TypeScript")
    # A new TypeScript Step holds its source inline. This one names a file.
    app.expect("Execution Profile", "Source", "Timeout")
    app.call(app.element("//select[@name='scriptSource']/option[@value='file']") + "/click", {})
    app.expect("TypeScript file")
    fill("scriptFile", "double.ts")
    app.click("Inputs")
    fill("fieldName", "count")
    app.call(app.element("//select[@name='fieldType']/option[@value='integer']") + "/click", {})
    app.click("Add input")
    fill("count", "21")
    app.click("Outputs")
    fill("fieldName", "answer")
    app.call(app.element("//select[@name='fieldType']/option[@value='integer']") + "/click", {})
    app.click("Add output")
    app.click("Save")
    app.expect("Saved", "export default")
    step = json.loads((folder / "compute.workflow.json").read_text())["steps"][0]
    assert step["typescript"]["inputs"] == {"count": 21}
    assert step["outputs"]["properties"]["answer"]["type"] == "integer"
    app.click("Test run")
    app.click("Start Workflow")
    app.expect("Review execution")
    app.call(app.element("//input[@name='decisionReason']") + "/value", {"text": "Disposable computation"})
    app.click("Approve")
    app.expect("Succeeded", "TypeScript finished")
    app.click("Data")
    app.expect("Count", "21", "Answer", "42")
    app.click("Details")
    app.expect("double.ts", "export default")
