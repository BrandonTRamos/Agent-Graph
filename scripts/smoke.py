"""Exercise installed binaries with real WebKitGTK and a disposable user home."""
import asyncio
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import time
from urllib import request, error

from monitor import monitor
from mcp_smoke import check_mcp
from approvals import check_approvals
from workflow_editor import exercise_editor
from composition import exercise_composition
from command_steps import exercise_commands
from github_steps import exercise_github
from typescript_steps import exercise_typescript
from trigger_smoke import exercise_triggers
from workflow_form import exercise_workflow_form
from smoke_projects import check_projects


def eventually(check, seconds=10):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        result = check()
        if result:
            return result
        time.sleep(0.05)
    raise AssertionError(f"Timed out waiting for {check}")


class Desktop:
    def __init__(self, port, binary):
        self.base = f"http://127.0.0.1:{port}"
        self.binary = str(binary)

    def call(self, path, payload=None, method=None):
        data = json.dumps(payload).encode() if payload is not None else None
        req = request.Request(self.base + path, data, {"Content-Type": "application/json"}, method=method)
        try:
            with request.urlopen(req, timeout=20) as response:
                return json.load(response)["value"]
        except error.HTTPError as exc:
            raise RuntimeError(exc.read().decode()) from exc

    def ready(self):
        try:
            return self.call("/status")["ready"]
        except error.URLError:
            return False

    def launch(self):
        eventually(self.ready)
        session = self.call("/session", {"capabilities": {"alwaysMatch": {
            "webkitgtk:browserOptions": {"binary": self.binary}
        }}})
        self.session = "/session/" + session["sessionId"]

    def close(self):
        self.call(self.session, method="DELETE")

    def evaluate(self, script, *args):
        return self.call(self.session + "/execute/sync", {
            "script": script, "args": args
        })

    def text(self):
        return self.evaluate("return document.body?.innerText || ''")

    def element(self, xpath):
        found = self.call(self.session + "/element", {"using": "xpath", "value": xpath})
        return self.session + "/element/" + next(iter(found.values()))

    def click(self, label):
        self.click_xpath(f"//button[normalize-space(.)='{label}' or @aria-label='{label}']")

    def click_xpath(self, xpath):
        # Graph fitting and incoming Workspace or review evidence can move
        # controls under the pointer. Wait for an enabled, hit-testable center.
        previous = None

        def ready():
            nonlocal previous
            center = self.evaluate("""
                const target = document.evaluate(arguments[0], document, null,
                    XPathResult.FIRST_ORDERED_NODE_TYPE, null).singleNodeValue;
                if (!target?.getClientRects().length || getComputedStyle(target).visibility !== 'visible')
                    return null;
                if (target.matches(':disabled')) return null;
                if (target.matches('.review-card, .approval button')) {
                    target.scrollIntoView({block: 'center', inline: 'nearest'});
                } else if (!target.closest('.react-flow')) return true;
                const rect = target.getBoundingClientRect();
                const x = rect.x + rect.width / 2, y = rect.y + rect.height / 2;
                return target.contains(document.elementFromPoint(x, y)) ? [x, y] : null;
            """, xpath)
            stable = center is True or (center is not None and center == previous)
            previous = center
            return stable

        eventually(ready)
        self.call(self.element(xpath) + "/click", {})

    def wait_seconds(self, seconds):
        field = self.element("//input[@type='number']")
        self.call(field + "/clear", {})
        self.call(field + "/value", {"text": str(seconds)})

    def expect(self, *words):
        try:
            def visible():
                text = self.text()
                return all(word in text for word in words)

            eventually(visible)
        except AssertionError:
            raise AssertionError(f"Expected {words} in {self.text()!r}") from None


def smoke(home):
    env = dict(os.environ, HOME=str(home), XDG_STATE_HOME=str(home / ".local/state"),
               XDG_DATA_HOME=str(home / ".local/share"), XDG_CONFIG_HOME=str(home / ".config"),
               XDG_CACHE_HOME=str(home / ".cache"), TAURI_WEBVIEW_AUTOMATION="true")
    subprocess.run(["scripts/install.sh", "--stage"], env=env, check=True)
    subprocess.run(["systemd-analyze", "--user", "verify",
                    home / ".config/systemd/user/agent-graph.service"], env=env, check=True)
    subprocess.run(["desktop-file-validate", home / ".local/share/applications/agent-graph.desktop"],
                   env=env, check=True)
    # Keep notification actions entirely inside the staged desktop test.
    tools = home / "test-tools"
    tools.mkdir()
    notify = tools / "notify-send"
    notify.write_text("#!/bin/sh\ncase \"$*\" in *--action=default=Open*Questions) echo default;; *) exit 1;; esac\n")
    notify.chmod(0o700)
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
            app.expect("Connected", "Start Run")
            app.wait_seconds(3)
            app.click("Start Run")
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
            app.wait_seconds(30)
            app.click("Start Run")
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
            app.click("Dashboard")
            exercise_workflow_form(app, home)
            app.click("Dashboard")
            check_projects(app, home)
            check_approvals(app, home)
            app.click("Dashboard")
            exercise_editor(app, home)
            exercise_composition(app, home)
            exercise_commands(app, home)
            exercise_github(app, home)
            exercise_typescript(app, home)
            check_mcp(app, home)
            app.close()
            app.launch()
            app.expect("Connected", "Start Run")
            exercise_triggers(app)
            app.close()
            service.terminate()
            service.wait(timeout=5)
            socket_path = home / ".local/state/agent-graph/control.sock"
            socket_path.unlink(missing_ok=True)
            asyncio.run(monitor(app, socket_path))
        finally:
            driver.terminate()
            driver.wait(timeout=5)
    finally:
        service.terminate()
        service.wait(timeout=5)


with tempfile.TemporaryDirectory() as directory:
    smoke(Path(directory))
    print("Installed desktop smoke passed")
