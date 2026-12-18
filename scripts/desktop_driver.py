"""WebKitGTK driver for the installed desktop exercises."""
import json
import time
from urllib import request, error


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
                if (target.matches('.review-card, .approval button, .workflow-card button')) {
                    target.scrollIntoView({block: 'center', inline: 'nearest'});
                } else if (!target.closest('.cv-stage')) return true;
                // The canvas pans a focused card or Loop tag into view.
                else if (document.activeElement !== target) target.focus();
                const rect = target.getBoundingClientRect();
                const x = rect.x + rect.width / 2, y = rect.y + rect.height / 2;
                return target.contains(document.elementFromPoint(x, y)) ? [x, y] : null;
            """, xpath)
            stable = center is True or (center is not None and center == previous)
            previous = center
            return stable

        eventually(ready)
        self.call(self.element(xpath) + "/click", {})

    def workflow_action(self, scope, file, action="Run"):
        # Global and Project workflows can share a filename.
        self.click_xpath(f"//div[contains(@class,'workflow-card')][.//small[normalize-space(.)='{scope} · {file}']]"
                         f"//button[normalize-space(.)='{action}']")

    def workflow_source(self, file, project=None):
        self.click("New Workflow")
        self.expect("Create Workflow", "Load Workflow", "Manage access")
        scope = "project" if project else "global"
        self.call(self.element(f"//dialog[@open]//option[@value='{scope}']") + "/click", {})
        if project:
            field = self.element("//dialog[@open]//input[@name='project']")
            self.call(field + "/clear", {})
            self.call(field + "/value", {"text": str(project)})
        self.call(self.element("//dialog[@open]//input[@name='file']") + "/value", {"text": file})

    def new_workflow(self, file, project=None):
        self.workflow_source(file, project)
        self.click("Create Workflow")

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


def stage_test_desktop(home, env):
    """Production must refuse WebDriver before opening a window or a socket."""
    import shutil
    import subprocess
    from pathlib import Path
    installed = home / ".local/bin/agent-graph"
    result = subprocess.run([installed], env=env, timeout=5)
    assert result.returncode == 78, "Production desktop accepted automation"
    shutil.copy2(Path(env["CARGO_TARGET_DIR"]) / "release/agent-graph-test", installed)
