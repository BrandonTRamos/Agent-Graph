"""Use the installed stdio adapter and a credential issued by the desktop."""
import json
import os
from pathlib import Path
import select
import subprocess
import time


def call(home, token, name, arguments):
    env = dict(os.environ, AGENT_GRAPH_TOKEN=token, XDG_STATE_HOME=str(home / ".local/state"))
    with subprocess.Popen([home / ".local/bin/agent-graph-mcp"], env=env,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as mcp:
        def send(method, params, request_id=None):
            message = {"jsonrpc": "2.0", "method": method, "params": params}
            if request_id is not None:
                message["id"] = request_id
            print(json.dumps(message), file=mcp.stdin, flush=True)
            if request_id is not None:
                assert select.select([mcp.stdout], [], [], 10)[0], "MCP response timed out"
                reply = json.loads(mcp.stdout.readline())
                assert reply["id"] == request_id
                return reply["result"]

        try:
            send("initialize", {"protocolVersion": "2025-11-25", "capabilities": {},
                                "clientInfo": {"name": "smoke", "version": "1"}}, 1)
            send("notifications/initialized", {})
            result = send("tools/call", {"name": name, "arguments": arguments}, 2)
            assert not result.get("isError")
            return result["structuredContent"]
        finally:
            mcp.stdin.close()
            try:
                mcp.wait(timeout=5)
            except subprocess.TimeoutExpired:
                mcp.kill()
                raise


def check_mcp(app, home):
    def fill(name, value):
        field = app.element(f"//dialog[@open]//*[@name='{name}']")
        app.call(field + "/clear", {})
        app.call(field + "/value", {"text": value})

    def grant():
        app.click("Trust and grants")
        app.expect("No agent grants")
        fill("agentLabel", "Editor")
        app.call(app.element("//select[@name='level']/option[@value='none']") + "/click", {})
        app.call(app.element("//input[@name='author']") + "/click", {})
        app.click("Grant access")
        app.expect("Copy this credential now")
        return app.evaluate("return document.querySelector('.workflow-access input[readonly]').value")

    app.click("Workflows")
    app.workflow_action("Global", "compute.workflow.json")
    app.click("Change Workflow")
    app.call(app.element("//dialog//option[@value='global']") + "/click", {})
    source = {"file": "mcp.workflow.json"}
    fill("file", source["file"])
    app.click("Manage access")
    definition = json.loads(Path("examples/review.workflow.json").read_text())
    definition["layout"] = {"zoom": 1.2}
    call(home, grant(), "saveWorkflow", {"source": source, "definition": definition})
    app.click("Load Workflow")
    app.expect("Issue number", "Edit Workflow")
    token = grant()
    start = time.monotonic()
    app.click("Edit Workflow")
    app.expect("Review decision", "Canvas", "Test run")
    opened = time.monotonic()
    fill("workflowName", "From the desktop")
    saving = time.monotonic()
    app.click("Save")
    app.expect("Saved")
    saved = time.monotonic()
    definition["name"] = "From the desktop"
    path = home / ".config/agent-graph/workflows" / source["file"]
    assert json.loads(path.read_text()) == definition
    definition["description"] = "From disk"
    changed = time.monotonic()
    path.write_text(json.dumps(definition))
    assert call(home, token, "loadWorkflow", {"source": source})["definition"] == definition
    app.expect("Changed on disk")
    observed = time.monotonic()
    app.click("Reload")
    app.click("JSON")
    app.expect("From disk")
    assert json.loads(app.evaluate("return document.querySelector('.ed-source').textContent")) == definition
    print("Editor seconds", dict(open=opened-start, save=saved-saving, disk=observed-changed), flush=True)
