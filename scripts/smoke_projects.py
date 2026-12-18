"""Drive the Projects and Workspace panels through the installed app."""
import subprocess
from pathlib import Path


def check_projects(app, home):
    repo = home / "example"
    repo.mkdir()

    def git(*args):
        subprocess.run(["git", "-C", repo, "-c", "user.name=Test", "-c",
                        "user.email=test@example.com", *args], check=True)

    git("init", "-q", "-b", "main")
    git("commit", "-q", "--allow-empty", "-m", "base")
    app.click("Projects")
    app.expect("Register Project")
    field = app.element("//input[@name='repository']")
    app.call(field + "/value", {"text": str(repo)})
    app.click("Register")
    app.click_xpath("//summary[normalize-space(.)='Test service (Wait sample)']")
    app.expect("main", "Start project Run")
    assert app.call(app.session + "/execute/sync", {
        "script": "return document.querySelector('.projects select').selectedOptions[0].text", "args": []
    }) == str(repo)
    app.click("Start project Run")
    app.click_xpath("//details[@class='workspace']/summary")
    app.expect("Isolated", str(repo), "agent-graph/run-", "Clean files", "Run still active")
    app.click("Cancel")
    app.expect("Recover Workspace", "Eligible for cleanup")
    app.click("Recover Workspace")
    app.expect("Recovered", "Clean up")
    app.click("Clean up")
    app.click("Confirm cleanup")
    app.expect("Workspace cleaned")
    assert (repo / ".git").is_dir()

    # Use the same registered repository through the Workflow form.
    folder = repo / ".agent-graph/workflows"
    folder.mkdir(parents=True)
    example = Path("examples/review.workflow.json")
    (folder / example.name).write_bytes(example.read_bytes())
    app.click("Projects")
    app.click("Dashboard")
    app.click("Open Workflow")
    app.click("Change Workflow")
    app.call(app.element("//dialog//option[@value='project']") + "/click", {})
    app.call(app.element("//dialog//input[@name='project']") + "/value", {"text": str(repo)})
    file = app.element("//dialog//input[@name='file']")
    app.call(file + "/clear", {})
    app.call(file + "/value", {"text": example.name})
    app.click("Load Workflow")
    app.expect("Review decision", "Issue number", "Approved")
    app.call(app.element("//dialog//input[@name='issue']") + "/value", {"text": "9"})
    app.call(app.element("//select[@name='approved']/option[@value='false']") + "/click", {})
    app.click("Start Workflow")
    app.expect("Review execution", "Execution changes")
    app.call(app.element("//input[@name='decisionReason']") + "/value", {"text": "Project checked"})
    app.click("Approve")
    app.click_xpath("//details[@class='workspace']/summary")
    app.click("All steps (3)")
    app.expect("Isolated", str(repo), "agent-graph/run-", "Route selected",
               "→ fix", "Skipped", "Eligible for cleanup")
    app.click("Request changes")
    app.click("Data")
    app.expect("Revise the change for issue 9.", "Changes requested")
