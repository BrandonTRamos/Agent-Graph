"""Exercise trust, agent access and a protected Step through the installed desktop."""
import json

from desktop_driver import ENTER, TAB, eventually


def check_approvals(app, home):
    folder = home / ".config/agent-graph/workflows"
    schema = {"type": "object", "properties": {}}
    prompt = folder / "ship.md"
    prompt.write_text("First build")
    workflow = {
        "version": 1, "name": "Deployment", "inputs": schema,
        "steps": [{"id": "ship", "promptFile": "ship.md", "approval": "Deploy build", "outputs": schema, "result": {}}],
    }
    (folder / "ship.workflow.json").write_text(json.dumps(workflow))

    def fill(name, text):
        field = app.element(f"//input[@name='{name}']")
        app.call(field + "/clear", {})
        app.call(field + "/value", {"text": text})

    app.click("Workflows")
    app.workflow_action("Global", "ship.workflow.json")
    app.expect("Deployment", "Trust and grants")
    app.click("Trust and grants")
    app.expect("No agent grants")
    app.call(app.element("//option[@value='trusted']") + "/click", {})
    app.click("Save trust")
    app.expect("Current trust · Trusted")
    fill("agentLabel", "Observer")
    app.click("Grant access")
    app.expect("Observer · Observe", "Copy this credential now")
    app.click("Revoke")
    app.expect("No agent grants")
    app.evaluate("document.querySelector('dialog.workflow').scrollTop = 0")
    app.click("Trust and grants")
    app.click("Start Workflow")
    app.expect("Let Ship proceed?", "Deployment is paused until you decide.", "Deploy build",
               "Lets this Attempt proceed with the requested action.",
               "Stops the Run before the Step starts.")
    assert "Resume to allow" not in app.text() and "Remember Full access" not in app.text()
    # An empty reason keeps the decision open and explains itself.
    for label in ("Reject and stop", "Approve and continue"):
        app.evaluate("document.activeElement.blur()")
        app.click(label)
        app.expect("Enter a reason before you approve or reject.", "Let Ship proceed?")
        assert focused(app) == "decisionReason"
    fill("decisionReason", "Wrong build")
    app.expect("Saved in the Run history.")
    app.click("Reject and stop")
    app.expect("Failed", "Rejected", "Wrong build")
    app.click("Retry")
    app.expect("Let Ship proceed?")
    fill("decisionReason", "Verified")
    app.click("Approve and continue")
    app.expect("Succeeded", "Verified")

    app.click("Workflows")
    app.workflow_action("Global", "ship.workflow.json")
    app.click("Trust and grants")
    app.expect("Current trust · Trusted")
    app.click("Reimport Workflow")
    app.click("Confirm reimport")
    app.expect("Current trust · Approve on change")
    app.evaluate("document.querySelector('dialog.workflow').scrollTop = 0")
    app.click("Trust and grants")
    app.click("Start Workflow")
    app.expect("Approve this Workflow?", "first revision",
               "Starts the Run and lets this exact revision run again without asking to start.")
    app.click_xpath("//section[@class='approval']//summary")
    app.expect("First build", "Approve on change", "ship.workflow.json")
    app.legible()
    fill("decisionReason", "Accept import")
    app.click("Approve and start")
    app.expect("Let Ship proceed?")
    fill("decisionReason", "Allow build")
    app.click("Approve and continue")
    app.expect("Succeeded", "Allow build")

    def start(file, trust=None):
        app.click("Workflows")
        app.workflow_action("Global", file)
        if trust:
            app.click("Trust and grants")
            app.expect("Save trust")
            app.call(app.element(f"//option[@value='{trust}']") + "/click", {})
            app.click("Save trust")
            app.expect("Current trust · " + {"everyRun": "Approve every run", "trusted": "Trusted"}[trust])
            app.evaluate("document.querySelector('dialog.workflow').scrollTop = 0")
            app.click("Trust and grants")
        app.click("Start Workflow")

    # The approved revision goes straight to its gate, as the panel said.
    start("ship.workflow.json")
    app.expect("Let Ship proceed?")
    fill("decisionReason", "Not needed")
    app.click("Reject and stop")
    app.expect("Failed", "Not needed")

    prompt.write_text("Next build")
    start("ship.workflow.json")
    app.expect("Approve this change?", "ship.md", "First build → Next build")
    fill("decisionReason", "Changed instructions")
    app.click("Reject and stop")
    app.expect("Failed", "Changed instructions")

    prompt.write_text("First build")
    start("ship.workflow.json", "everyRun")
    app.expect("Start this Run?", "Nothing has changed since the last approved revision.",
               "Starts this Run only. The next Run will ask again.")
    check_graph_visible(app)
    approve_by_keyboard(app, "Checked by keyboard")
    app.expect("Let Ship proceed?", "Checked by keyboard")
    fill("decisionReason", "Done")
    app.click("Reject and stop")
    app.expect("Failed", "Done")
    check_full_access(app, folder, start, fill)
    print("Journey gate", flush=True)


def focused(app):
    return app.evaluate("return document.activeElement.name || document.activeElement.innerText.trim()")


def approve_by_keyboard(app, reason):
    """Reach the field, explain and approve without a pointer."""
    app.evaluate("document.activeElement.blur()")
    for _ in range(60):
        app.key(TAB)
        if focused(app) == "decisionReason":
            break
    assert focused(app) == "decisionReason"
    for letter in reason:
        app.key(letter)
    app.key(TAB)
    assert focused(app) == "Approve and start"
    app.key(ENTER)


def check_graph_visible(app):
    """The panel leaves the graph on screen from the smallest window up."""
    before = app.call(app.session + "/window/rect")
    for width, height in ((620, 460), (712, 811), (1080, 740)):
        app.call(app.session + "/window/rect", {"width": width, "height": height})
        eventually(lambda: app.evaluate("return innerWidth") == width)
        assert app.evaluate("""
            const panel = document.querySelector('.approval').getBoundingClientRect();
            const graph = document.querySelector('.cv-stage').getBoundingClientRect();
            const footer = document.querySelector('footer').getBoundingClientRect();
            return graph.top >= panel.bottom && graph.bottom <= footer.top &&
                graph.height >= 80 && graph.width >= 250;
        """), (width, height)
    app.call(app.session + "/window/rect", {"width": before["width"], "height": before["height"]})


def check_full_access(app, folder, start, fill):
    empty = {"type": "object", "properties": {}}
    wide = {"version": 1, "name": "Host check", "inputs": empty, "steps": [
        {"id": "first", "profile": "fullAccess", "outputs": empty, "result": {}, "next": [{"to": "second"}]},
        {"id": "second", "profile": "fullAccess", "outputs": empty, "result": {}}]}
    (folder / "wide.workflow.json").write_text(json.dumps(wide))
    question = "Allow Full access for First?"
    start("wide.workflow.json", "trusted")
    app.expect(question, "Full access bypasses Workflow controls.",
               "Lets all Full access Steps in this Run reach files and credentials outside Workflow controls.",
               "Stops the Run before the Step starts.", "Remember Full access for this exact revision")
    fill("decisionReason", "This Run")
    app.click("Allow Full access")
    # One decision covers both Steps, but only in this Run.
    app.expect("Succeeded", "This Run")
    assert "Allow Full access" not in app.text()
    start("wide.workflow.json")
    app.expect(question)
    app.call(app.element("//section[@class='approval']//input[@type='checkbox']") + "/click", {})
    fill("decisionReason", "This revision")
    app.click("Allow Full access")
    app.expect("Succeeded", "This revision")
    start("wide.workflow.json")
    app.expect("Host check", "Succeeded")
    assert question not in app.text() and "This revision" not in app.text()
