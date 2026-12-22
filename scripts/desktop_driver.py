"""WebKitGTK driver for the installed desktop exercises."""
import json
import os
from pathlib import Path
from select import poll, POLLIN
import time
from urllib import request, error


# WebDriver special key values.
TAB, ENTER, ESCAPE, SHIFT, CTRL = "\ue004", "\ue007", "\ue00c", "\ue008", "\ue009"
ALT, UP, RIGHT, DOWN = "\ue00a", "\ue013", "\ue014", "\ue015"
LEFT, HOME, END = "\ue012", "\ue011", "\ue010"


def children(pid):
    for file in Path(f"/proc/{pid}/task").glob("*/children"):
        for child in file.read_text().split():
            yield int(child)
            yield from children(child)


def eventually(check, seconds=10):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        result = check()
        if result:
            return result
        time.sleep(0.05)
    raise AssertionError(f"Timed out waiting for {check}")


class MissingText(AssertionError):
    """Keep the page body and any grant credentials out of failure output."""

    def __init__(self, words):
        super().__init__("Expected text did not appear")
        self.words = words


class Desktop:
    def __init__(self, port, binary, driver_pid=None):
        self.driver_pid = driver_pid
        self.base = f"http://127.0.0.1:{port}"
        self.binary = str(binary)
        self.session = None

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

    def check_errors(self):
        assert self.evaluate("return window.__journeyErrors") == 0, "Uncaught UI error"

    def close(self):
        if not self.session:
            return
        # WebKit can still be writing to its profile after session deletion.
        # Hold identities across reparenting, including on assertion failure.
        handles = set()
        pending = poll()
        try:
            try:
                if self.driver_pid:
                    for pid in children(self.driver_pid):
                        try:
                            handle = os.pidfd_open(pid)
                        except ProcessLookupError:
                            continue
                        handles.add(handle)
                        pending.register(handle, POLLIN)
                    if not handles:
                        raise RuntimeError("Installed client missing")
                self.check_errors()
            finally:
                self.call(self.session, method="DELETE")
                self.session = None
                while handles:
                    ready = pending.poll(5000)
                    if not ready:
                        raise RuntimeError("Installed client did not exit")
                    for handle, _ in ready:
                        pending.unregister(handle)
                        handles.remove(handle)
                        os.close(handle)
        finally:
            for handle in handles:
                os.close(handle)

    def evaluate(self, script, *args):
        return self.call(self.session + "/execute/sync", {
            "script": script, "args": args
        })

    def legible(self):
        """Text size, contrast and outlines on the current page, in both themes."""
        script = (Path(__file__).parent / "legibility.js").read_text()
        toggle = "document.documentElement.classList.toggle('light', arguments[0]);"
        light = self.evaluate("return document.documentElement.classList.contains('light')")
        for theme in (not light, light):
            self.evaluate(toggle, theme)
            problems = self.evaluate(script)
            assert not problems, problems

    def choose_theme(self, name):
        self.call(self.element(f"//footer//select/option[.='{name}']") + "/click", {})

    def text(self):
        return self.evaluate("return document.body?.innerText || ''")

    def element(self, xpath):
        found = self.call(self.session + "/element", {"using": "xpath", "value": xpath})
        return self.session + "/element/" + next(iter(found.values()))

    def fill(self, field, text):
        """Type over a field's value. WebDriver's clear is invisible to React,
        which puts the old value back whenever it next renders the field."""
        element = {"element-6066-11e4-a52e-4f735466cecf": field.rsplit("/", 1)[1]}
        self.evaluate("arguments[0].focus(); arguments[0].select()", element)
        self.call(field + "/value", {"text": text})

    def key(self, *keys):
        self.call(self.session + "/actions", {"actions": [{
            "type": "key", "id": "keyboard",
            "actions": ([{"type": "keyDown", "value": key} for key in keys] +
                        [{"type": "keyUp", "value": key} for key in reversed(keys)]),
        }]})

    def click(self, label):
        # Graph cards, dashboard rows and reviewers are named by everything
        # they show. Find those by title.
        titled = "contains(@class,'summary') or ancestor::*[contains(@class,'cv-run') or contains(@class,'inspectors')]"
        self.click_xpath(f"//button[normalize-space(.)='{label}' or @aria-label='{label}' or "
                         f"({titled}) and .//*[self::b or self::strong][normalize-space(.)='{label}']]")

    def click_step(self, step):
        """Select a card in the editor by its ID."""
        self.click_xpath(f"//dialog[@open]//*[@data-card='{step}']/button[contains(@class,'cv-body')]")

    def click_loop(self, step):
        self.click_xpath(f"//button[@data-loop='{step}']")

    def names(self, selector):
        """The names WebKit gives assistive technology, in document order."""
        found = self.call(self.session + "/elements", {"using": "css selector", "value": selector})
        return [" ".join(self.call(self.session + "/element/" + next(iter(item.values())) + "/computedlabel").split())
                for item in found]

    def announced(self):
        return self.evaluate("return document.querySelector('.spoken[aria-live=polite]').textContent")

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
                // A pending Save or Reload makes the whole editor inert,
                // including buttons which remain visible and enabled.
                if (target.matches(':disabled') || target.closest('[inert]')) return null;
                if (target.matches('.round button, .approval button, .workflow-card button')) {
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
            self.fill(field, str(project))
        self.call(self.element("//dialog[@open]//input[@name='file']") + "/value", {"text": file})

    def saved_workflow(self, name):
        """The picker's option for a saved file, once the service has listed it."""
        xpath = f"//dialog[@open]//option[normalize-space(.)='{name}']"
        eventually(lambda: self.evaluate(
            "return document.evaluate(arguments[0], document, null, XPathResult.BOOLEAN_TYPE, null).booleanValue",
            xpath))
        return self.element(xpath)

    def new_workflow(self, file, project=None):
        self.workflow_source(file, project)
        self.click("Create Workflow")

    def wait_seconds(self, seconds):
        field = self.element("//input[@type='number']")
        self.fill(field, str(seconds))

    def expect(self, *words):
        try:
            def visible():
                text = self.text()
                return all(word in text for word in words)

            eventually(visible)
        except AssertionError:
            raise MissingText(words) from None


def stage_test_desktop(home, env):
    """Production must refuse WebDriver before opening a window or a socket."""
    import shutil
    import subprocess
    from pathlib import Path
    installed = home / ".local/bin/agent-graph"
    for name in ("TAURI_WEBVIEW_AUTOMATION", "WEBKIT_INSPECTOR_SERVER", "WEBKIT_INSPECTOR_HTTP_SERVER"):
        probe = {k: v for k, v in env.items() if k != "TAURI_WEBVIEW_AUTOMATION"}
        probe[name] = "true" if name == "TAURI_WEBVIEW_AUTOMATION" else "127.0.0.1:0"
        result = subprocess.run([installed], env=probe, timeout=5, capture_output=True)
        assert result.returncode == 78 and b"Remote desktop control disabled" in result.stderr, name
    shutil.copy2(Path(env["CARGO_TARGET_DIR"]) / "release/agent-graph-test", installed)
