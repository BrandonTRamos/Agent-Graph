"""Same Open PR edit as Firefox, via the installed desktop and a second client."""
import json
from pathlib import Path

from desktop_driver import CTRL, ENTER, ESCAPE, SHIFT, TAB, eventually
from keyboard import exercise_tabs, walk_focus
from mcp_smoke import call


def focused(app, name):
    # Only use controls with native naming semantics in this traversal.
    actual = app.evaluate("""
        const e = document.activeElement;
        const box = e.getBoundingClientRect();
        if (e.disabled || e.closest('[inert],[aria-hidden=true]') ||
            !e.contains(document.elementFromPoint(box.x+box.width/2, box.y+box.height/2)))
          return null;
        return e.getAttribute("aria-label") || e.labels?.[0]?.firstChild.textContent.trim()
            || e.innerText.trim() || e.title;
    """)
    assert actual == name, (name, actual)


def keyboard(app):
    app.click("Workflows")
    app.click_xpath("//input[@aria-label='Filter workflows']")
    app.key(TAB)
    focused(app, "New Workflow")
    app.key(ENTER)
    app.expect("Create Workflow")
    focused(app, "Close")
    for name in ["Scope", "Workflow file", "Create Workflow"]:
        app.key(TAB)
        focused(app, name)
    app.key(SHIFT, TAB)
    focused(app, "Workflow file")
    app.key(ESCAPE)
    eventually(lambda: not app.evaluate("return !!document.querySelector('dialog[open]')"))
    focused(app, "New Workflow")
    app.key(TAB)
    focused(app, "Refresh")
    print("Journey keyboard", flush=True)


def exercise_save(app, home):
    keyboard(app)
    project = home / "author"
    folder = project / ".agent-graph/workflows"
    folder.mkdir(parents=True)
    file = "workflow-editor.workflow.json"
    expected = json.loads((Path("docs/design") / file).read_text())
    (folder / file).write_text(json.dumps(expected))
    app.workflow_source(file, project)
    app.click("Load Workflow")
    app.expect("Issue to PR", "Edit Workflow")
    app.click("Trust and grants")
    app.expect("No agent grants")
    app.call(app.element("//input[@name='agentLabel']") + "/value", {"text": "Journey"})
    app.call(app.element("//input[@name='author']") + "/click", {})
    app.click("Grant access")
    app.expect("Copy this credential now")
    token = app.evaluate("return document.querySelector('.workflow-access input[readonly]').value")
    source = {"source": {"project": str(project), "file": file}}
    assert call(home, token, "loadWorkflow", source)["definition"] == expected
    app.click("Trust and grants")
    app.click("Edit Workflow")
    app.expect("Canvas", "Run tests")
    app.click_step("tests")
    exercise_tabs(app, ".ed-inspector", ["Setup", "Routes"])
    walk_focus(app)
    app.click("Wait")
    app.expect("Wait Step", "Unsaved changes")
    app.key(CTRL, "z")
    app.expect("Saved")
    app.key(CTRL, SHIFT, "z")
    app.expect("Unsaved changes")
    app.click_xpath("//dialog//*[@data-card and .//*[normalize-space(.)='Wait']]/button[contains(@class,'cv-body')]")
    app.click("Remove Step")
    # Removing the insertion is itself a draft edit. Verify every route
    # against the original instead of inferring equality from the dirty flag.
    app.click("JSON")
    assert json.loads(app.evaluate("return document.querySelector('.ed-source').textContent")) == expected
    app.click("Canvas")
    app.click_step("open")
    assert app.evaluate("""
        const card = document.querySelector('[data-card=open][aria-current=true] .cv-body');
        return card && getComputedStyle(card).boxShadow !== 'none' && card.getClientRects().length;
    """)
    field = app.element("//input[@name='stepName']")
    app.call(field + "/clear", {})
    app.call(field + "/value", {"text": "Open PR"})
    expected["steps"][0]["loop"]["steps"][3]["name"] = "Open PR"
    app.expect("Unsaved changes")
    app.call(app.session + "/window/rect", {"width": 640, "height": 700})
    eventually(lambda: app.evaluate("return innerWidth <= 640 && innerWidth >= 620"))
    assert app.evaluate("""
        return ['Validate','Save'].every(title => {
          const button = document.querySelector('.ed-head button[title="'+title+'"]');
          const b = button.getBoundingClientRect();
          return b.left >= 0 && b.right <= innerWidth && b.height >= 24 && b.width >= 24 &&
              button.contains(document.elementFromPoint(b.x+b.width/2, b.y+b.height/2));
        });
    """)
    app.click("Validate")
    app.expect("Graph valid", "Unsaved changes")
    app.click("Save")
    app.expect("Saved")
    assert call(home, token, "loadWorkflow", source)["definition"] == expected
    print("Journey save", flush=True)
    app.click("Close editor")
    app.click("Change Workflow")
    app.click("Load Workflow")
    app.click("Edit Workflow")
    app.expect("Open PR")
    app.click("JSON")
    assert json.loads(app.evaluate("return document.querySelector('.ed-source').textContent")) == expected
    app.click("Close editor")
    app.click("Close")
    app.call(app.session + "/window/rect", {"width": 1080, "height": 740})
    eventually(lambda: app.evaluate("return innerWidth > 900"))
    app.check_errors()
    print("Journey reopen", flush=True)
