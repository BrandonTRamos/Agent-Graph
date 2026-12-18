"""Exercise installed binaries with real WebKitGTK and a disposable user home."""
import asyncio
import os
from pathlib import Path
import socket
import subprocess
import tempfile
from desktop_driver import Desktop

from monitor import monitor
from mcp_smoke import check_mcp
from approvals import check_approvals
from workflow_editor import exercise_editor
from composition import exercise_composition
from command_steps import disconnected_implementation, exercise_commands
from github_steps import exercise_github
from typescript_steps import exercise_typescript
from trigger_smoke import exercise_triggers
from workflow_form import exercise_workflow_form
from smoke_projects import check_projects


def start_wait(app, seconds):
    app.click("Projects")
    app.click_xpath("//summary[normalize-space(.)='Test service (Wait sample)']")
    app.expect("Start Run")
    app.wait_seconds(seconds)
    app.click("Start Run")


def check_headers(app):
    for view in ("Inbox", "Runs", "Projects", "Workflows", "Dashboard"):
        app.click(view)
        assert app.evaluate("""
            const header = document.querySelector('main > header:not([hidden])');
            return header?.querySelector('h1')?.innerText === arguments[0] &&
                !!header.querySelector('select[aria-label=Project]:enabled') &&
                !header.querySelector('.lucide-folder-open') &&
                ![...document.querySelectorAll('button')].some(b =>
                    b.getAttribute('aria-label') === 'Open Workflow' || b.textContent.includes('Open Workflow'));
        """, view), f"Unexpected {view} header"


def check_empty_library(app, home):
    # Neither granting creation nor loading an unregistered file needs a card.
    app.click("Workflows")
    app.expect("Create a global workflow")
    app.workflow_source("uncreated.workflow.json")
    app.click("Manage access")
    app.click("Trust and grants")
    app.expect("No agent grants")
    app.click("Close")

    project = home / "unregistered"
    folder = project / ".agent-graph/workflows"
    folder.mkdir(parents=True)
    sample = Path("examples/review.workflow.json")
    (folder / sample.name).write_bytes(sample.read_bytes())
    app.workflow_source(sample.name, project)
    assert app.evaluate("return document.querySelectorAll('dialog[open] > form').length === 1")
    app.click("Load Workflow")
    app.expect("Review decision", "Issue number", "Edit Workflow", "Start Workflow")
    assert "Create Workflow" not in app.text()
    app.click("Change Workflow")
    app.expect("Load Workflow", "Manage access")
    app.click("Close")


def check_library(app, home):
    # The composition exercise saved a global Workflow with an inline Loop.
    app.click("Workflows")
    app.expect("Workflows", "Global · repeat.workflow.json")
    assert "Run directly" not in app.text()
    app.click("example")
    app.expect("Global · repeat.workflow.json", "example · review.workflow.json")
    app.workflow_action("example", "review.workflow.json", "Access")
    app.expect("Workflow access", "Current trust · Approve on change")
    app.click("Close")
    app.workflow_action("Global", "repeat.workflow.json", "Edit")
    app.expect("Canvas", "Test run")
    assert app.evaluate("return document.querySelector('dialog[open] h1').textContent === 'Repeat'")
    app.click("Close editor")
    assert not app.evaluate("return !!document.querySelector('dialog[open]')")
    app.workflow_action("Global", "repeat.workflow.json")
    app.click("Change Workflow")
    app.expect("Saved project workflows")
    saved = app.element("//dialog[@open]//option[normalize-space(.)='example · review.workflow.json']")
    app.call(saved + "/click", {})
    app.expect("Issue number", "Approved", "Start Workflow")
    app.click("Close")

    # A Run from a stale card must offer the current files in the picker.
    original = home / "example/.agent-graph/workflows/review.workflow.json"
    moved = original.rename(original.with_name("moved.workflow.json"))
    try:
        app.workflow_action("example", original.name)
        app.expect("Missing Workflow", "Saved project workflows")
        assert app.evaluate("""
            const names = [...document.querySelectorAll('dialog[open] option')].map(o => o.text);
            return names.includes('example · moved.workflow.json') &&
                !names.includes('example · review.workflow.json');
        """)
        app.click("Close")
    finally:
        moved.rename(original)
    app.click("All projects")


def check_project_picker(app, home):
    # The header selection supplies the default even with no matching cards.
    selector = "//header/select[@aria-label='Project']"
    app.call(app.element(selector + "/option[.='example']") + "/click", {})
    search = app.element("//input[@aria-label='Filter workflows']")
    app.call(search + "/value", {"text": "no-such-workflow"})
    app.expect("No workflows match this filter.")
    app.click("New Workflow")
    app.expect("Repository directory", "Create Workflow", "Load Workflow", "Manage access")
    assert app.evaluate("""
        const form = document.querySelector('dialog[open] form');
        return form.elements.project.value === arguments[0] && form.elements.file.value === '';
    """, str(home / "example"))
    app.click("Close")
    app.call(app.element(selector + "/option[@value='']") + "/click", {})
    app.click("Dashboard")
    app.click("Workflows")
    app.expect("Global · repeat.workflow.json")


def smoke(home, isolation=False):
    env = dict(os.environ, HOME=str(home), XDG_STATE_HOME=str(home / ".local/state"),
               XDG_DATA_HOME=str(home / ".local/share"), XDG_CONFIG_HOME=str(home / ".config"),
               XDG_CACHE_HOME=str(home / ".cache"), TAURI_WEBVIEW_AUTOMATION="true")
    subprocess.run(["scripts/install.sh", "--stage"], env=env, check=True)
    from desktop_driver import stage_test_desktop
    stage_test_desktop(home, env)
    subprocess.run(["systemd-analyze", "--user", "verify",
                    home / ".config/systemd/user/agent-graph.service"], env=env, check=True)
    subprocess.run(["desktop-file-validate", home / ".local/share/applications/agent-graph.desktop"],
                   env=env, check=True)
    # Keep notification actions entirely inside the staged desktop test.
    tools = home / "test-tools"
    tools.mkdir()
    opener = tools / "xdg-open"
    opener.write_text('#!/bin/sh\nprintf "%s" "$1" > "$HOME/opened-url"\n')
    opener.chmod(0o700)
    env["PATH"] = str(tools) + os.pathsep + env["PATH"]
    binaries = home / ".local/bin"
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    service = subprocess.Popen([binaries / "agent-graph-service"], env=env, stdout=subprocess.PIPE)
    try:
        assert service.stdout.readline().startswith(b"Ready")
        driver = subprocess.Popen(["WebKitWebDriver", f"--port={port}"], env=env)
        try:
            app = Desktop(port, binaries / "agent-graph")
            app.launch()
            app.expect("Connected", "Dashboard")
            if isolation:
                from benchmark import children, resources
                from select import poll, POLLIN
                assert resources(service.pid)["Pss"] > 0
                start_wait(app, 3)
                app.expect("Run #1", "Running", "Coordinator", "Host", "Attempt 1")
                # Hold identities across reparenting. WebKit can still update
                # its profile after WebDriver acknowledges session deletion.
                pending = poll()
                handles = []
                try:
                    for pid in children(driver.pid):
                        handle = os.pidfd_open(pid)
                        handles.append(handle)
                        pending.register(handle, POLLIN)
                    assert handles
                    app.close()
                    for _ in range(len(handles)):
                        ready = pending.poll(5000)
                        assert ready, "Installed client did not exit"
                        for handle, _ in ready:
                            pending.unregister(handle)
                            handles.remove(handle)
                            os.close(handle)
                        if not handles:
                            break
                finally:
                    for handle in handles:
                        os.close(handle)
                return
            check_headers(app)
            check_empty_library(app, home)
            start_wait(app, 3)
            app.expect("Run #1", "Running", "Coordinator", "Host", "Attempt 1")
            app.close()
            app.launch()
            app.expect("Recent runs", "Wait · 3 s")
            app.click("Wait · 3 s")
            app.expect("Run #1", "Succeeded", "Waited 3 s")
            assert app.text().count("Run started") == 1
            app.click("Report")
            app.expect("Wait complete")
            assert app.text().count("Run succeeded") == 1
            app.click("Dashboard")
            start_wait(app, 30)
            app.expect("Run #2", "Running")
            app.click("Pause")
            app.expect("Paused", "Wait still running")
            service.kill()
            service.wait(timeout=5)
            app.expect("Offline")
            service = subprocess.Popen([binaries / "agent-graph-service"], env=env, stdout=subprocess.PIPE)
            assert service.stdout.readline().startswith(b"Ready")
            app.expect("Connected", "Paused")
            assert app.text().count("Run paused") == 1
            app.click("Resume")
            app.expect("Run resumed")
            app.click("Cancel")
            app.expect("Cancelled", "No remaining effects")
            app.click("Retry")
            app.expect("Running", "Attempt 1", "Attempt 2", "Run retried")
            app.click("Projects")
            app.click("Dashboard")
            exercise_workflow_form(app, home)
            app.click("Dashboard")
            check_projects(app, home)
            check_approvals(app, home)
            exercise_editor(app, home)
            exercise_composition(app, home)
            check_library(app, home)
            check_project_picker(app, home)
            exercise_commands(app, home)
            exercise_github(app, home)
            exercise_typescript(app, home)
            check_mcp(app, home)
            app.close()
            app.launch()
            app.expect("Connected", "Workflows")
            exercise_triggers(app)
            disconnected_implementation(app, home)
            app.close()
            service.terminate()
            service.wait(timeout=5)
            socket_path = home / ".local/state/agent-graph/control.sock"
            socket_path.unlink(missing_ok=True)
            daemon = subprocess.Popen(["python3", "-B", "scripts/notification_daemon.py"],
                                      stdout=subprocess.PIPE)
            try:
                assert daemon.stdout.readline() == b"Ready\n"
                asyncio.run(monitor(app, socket_path))
            finally:
                daemon.terminate()
                daemon.wait(timeout=5)
        finally:
            driver.terminate()
            driver.wait(timeout=5)
    finally:
        service.terminate()
        service.wait(timeout=5)


if __name__ == "__main__":
    import sys

    if not __debug__:
        sys.exit("The installed checks require Python assertions.")
    with tempfile.TemporaryDirectory() as directory:
        if sys.argv[1:] == ["--benchmark"]:
            from benchmark import benchmark
            benchmark(Path(directory))
            print("Installed benchmark passed")
        elif sys.argv[1:] == ["--isolation"]:
            smoke(Path(directory), isolation=True)
            print("Isolation probe complete")
        else:
            assert not sys.argv[1:], "Usage: scripts/smoke.sh [--benchmark]"
            smoke(Path(directory))
            print("Installed desktop smoke passed")
