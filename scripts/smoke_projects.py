"""Drive the Projects and Workspace panels through the installed app."""
import subprocess


def check_projects(app, home):
    repo = home / "example"
    repo.mkdir()

    def git(*args):
        subprocess.run(["git", "-C", repo, "-c", "user.name=Test", "-c",
                        "user.email=test@example.com", *args], check=True)

    git("init", "-q", "-b", "main")
    git("commit", "-q", "--allow-empty", "-m", "base")
    app.expect("Projects")
    app.call(app.element("//summary[normalize-space(.)='Projects']") + "/click", {})
    field = app.element("//input[@name='repository']")
    app.call(field + "/value", {"text": str(repo)})
    app.click("Register")
    app.expect("main", "Start project Run")
    assert app.call(app.session + "/execute/sync", {
        "script": "return document.querySelector('.projects select').selectedOptions[0].text", "args": []
    }) == str(repo)
    app.click("Start project Run")
    app.expect("Isolated", str(repo), "agent-graph/run-", "Clean files", "Run still active")
    app.click("Cancel")
    app.expect("Recover Workspace", "Eligible for cleanup")
    app.click("Recover Workspace")
    app.expect("Recovered", "Clean up")
    app.click("Clean up")
    app.click("Confirm cleanup")
    app.expect("Workspace cleaned")
    assert (repo / ".git").is_dir()
