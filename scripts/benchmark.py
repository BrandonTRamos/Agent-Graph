"""Measure the installed release client. Run via scripts/smoke.sh --benchmark."""
import asyncio
import json
import os
from pathlib import Path
import socket
import statistics
import subprocess
import time

from websockets import unix_serve

from desktop_driver import Desktop, eventually
from monitor import event, run, step


def resources(pid):
    proc = Path("/proc") / str(pid)
    fields = (proc / "stat").read_text().rsplit(")", 1)[1].split()
    memory = {line.split(":")[0]: int(line.split()[1]) * 1024
              for line in (proc / "smaps_rollup").read_text().splitlines()
              if line.startswith(("Rss:", "Pss:"))}
    return dict(name=(proc / "comm").read_text().strip(),
                ticks=int(fields[11]) + int(fields[12]), **memory)


def children(pid):
    for file in Path(f"/proc/{pid}/task").glob("*/children"):
        for child in file.read_text().split():
            yield int(child)
            yield from children(child)


def idle(driver, service):
    time.sleep(5)
    pids = list(children(driver.pid)) + [service.pid]
    samples = []
    for i in range(7):
        if i:
            time.sleep(5)
        assert set(children(driver.pid)) == set(pids[:-1])
        samples.append((time.monotonic(), [resources(p) for p in pids]))
    elapsed = samples[-1][0] - samples[0][0]
    rows = []
    for index, last in enumerate(samples[-1][1]):
        ticks = last["ticks"] - samples[0][1][index]["ticks"]
        rows.append(dict(name=last["name"], cpu=100*ticks/os.sysconf("SC_CLK_TCK")/elapsed,
                         **{k: sum(s[index][k] for _, s in samples)/len(samples)/1e6
                            for k in ["Pss", "Rss"]}))
    print("idle", elapsed, rows, flush=True)
    for name in ("agent-graph", "WebKitNetwork", "WebKitWeb"):
        assert any(row["name"].startswith(name) for row in rows[:-1]), name
    return {k: sum(row[k] for row in rows[:-1]) for k in ["Pss", "Rss", "cpu"]}


# Count actual viewport changes at rendering opportunities. Exercise the
# canvas's own pointer and wheel handlers, not a CSS animation or an idle
# requestAnimationFrame counter. A plain wheel pans; Ctrl and the wheel zoom.
MOTION = """
const mode = arguments[0], done = arguments[1];
const stage = document.querySelector('.cv-stage');
const world = document.querySelector('.cv-world');
const rect = stage.getBoundingClientRect();
// Empty space beside the graph, where a press pans.
const options = { view: window, bubbles: true, cancelable: true,
    pointerId: 1, pointerType: 'mouse', isPrimary: true,
    clientX: rect.x + 12, clientY: rect.y + rect.height/2 };
let previous = world.style.transform, frames = 0, changes = 0;
let start = performance.now();
if (mode === 'pan')
    stage.dispatchEvent(new PointerEvent('pointerdown', {...options, button:0, buttons:1}));
function update() {
    const elapsed = performance.now() - start;
    if (world.style.transform !== previous) changes++;
    previous = world.style.transform;
    if (elapsed >= 5000) {
        if (mode === 'pan') stage.dispatchEvent(new PointerEvent('pointerup', options));
        done({mode, elapsed, frames, changes, fps: changes * 1000/elapsed});
        return;
    }
    frames++;
    if (mode === 'pan')
        stage.dispatchEvent(new PointerEvent('pointermove', {...options, buttons:1,
            clientX: options.clientX + Math.abs((frames * 4) % 400 - 200)}));
    else
        stage.dispatchEvent(new WheelEvent('wheel', {...options, ctrlKey: true,
            clientX: rect.x + rect.width/2, deltaY: Math.floor(elapsed/500)%2 ? 8 : -8}));
    requestAnimationFrame(update);
}
update();
"""

# Card redraws while the 20 streams keep arriving and nothing on the cards
# changes: each new event batch must not redraw an unchanged card.
REDRAWS = """
const done = arguments[0];
const before = globalThis.agentGraphRenders.cards;
setTimeout(() => done(globalThis.agentGraphRenders.cards - before), 3000);
"""

LATENCY = """
const done = arguments[0], samples = [];
function select() {
    let down = samples.length%2 === 0;
    let start = performance.now();
    window.dispatchEvent(new KeyboardEvent('keydown',
        {key: down ? 'ArrowDown' : 'ArrowUp', altKey:true}));
    function check() {
        const title = document.querySelector('aside h1');
        if (title?.innerText !== (down ? 'Agent 1' : 'Agent 0') || !title.offsetWidth)
            return requestAnimationFrame(check);
        requestAnimationFrame(() => {
            samples.push(performance.now()-start);
            if (samples.length === 30) done(samples);
            else setTimeout(select, 100);
        });
    }
    requestAnimationFrame(check);
}
select();
"""


async def stress(app, path):
    steps = [step(f"Agent {i}", "running") if i < 20 else
             dict(id=f"Step {i}", attempts=[], host="linux-01") for i in range(500)]
    graph = run(184, "Bench", "Stream load", "running", steps)
    batches = []

    async def watch(ws):
        request = json.loads(await ws.recv())
        if request == {"op": "projects"}:
            await ws.send(json.dumps({"projects": []}))
            await ws.wait_closed()
            return
        assert request == {"op": "watch", "after": 0}
        while True:
            batch = len(batches)
            events = [event(batch*20+i+1, f"Agent {i}", f"Update {i}/{batch}", kind="agentMessage")
                      for i in range(20)]
            await ws.send(json.dumps(dict(cursor=events[-1]["seq"], runs=[graph], events=events)))
            batches.append(time.monotonic())
            try:
                await asyncio.wait_for(ws.wait_closed(), .2)
                break
            except asyncio.TimeoutError:
                pass

    async with unix_serve(watch, path=path):
        await asyncio.to_thread(app.launch)
        await asyncio.to_thread(app.expect, "Stream load")
        await asyncio.to_thread(app.click, "Stream load")
        await asyncio.to_thread(app.expect, "500 complete", "Update 0/", "Agent 0")
        await asyncio.to_thread(eventually, lambda: app.evaluate(
            "return !!document.querySelector('[data-card] .cv-body') && !!document.querySelector('.cv-route')"))
        print("viewport", app.evaluate("return [innerWidth,innerHeight,devicePixelRatio]"), flush=True)
        results = []
        for script, args in [(MOTION, ["pan"]), (MOTION, ["zoom"]), (LATENCY, [])]:
            before = len(batches)
            result = await asyncio.to_thread(app.call, app.session + "/execute/async",
                                             {"script": script, "args": args})
            end = len(batches)
            print("load", end-before, "batches", result, flush=True)
            assert end-before >= 10
            await asyncio.to_thread(app.expect, f"Update 0/{end-1}")
            results.append(result)
        before = len(batches)
        redraws = await asyncio.to_thread(app.call, app.session + "/execute/async",
                                          {"script": REDRAWS, "args": []})
        streamed = len(batches) - before
        print("redraws", dict(cards=redraws, batches=streamed), flush=True)
        assert streamed >= 5 and redraws == 0, "Unchanged cards were redrawn"
        await asyncio.to_thread(app.click, "Replay")
        assert app.evaluate("""
            return Number(document.querySelector('[aria-label="Replay to event"]').max)+1
        """) >= end*20, "Replay missed activity from the concurrent streams"
        await asyncio.to_thread(app.close)
        return results


def benchmark(home):
    env = dict(os.environ, HOME=str(home), XDG_STATE_HOME=str(home / ".local/state"),
               XDG_DATA_HOME=str(home / ".local/share"), XDG_CONFIG_HOME=str(home / ".config"),
               XDG_CACHE_HOME=str(home / ".cache"), TAURI_WEBVIEW_AUTOMATION="true")
    subprocess.run(["scripts/install.sh", "--stage"], env=env, check=True)
    from desktop_driver import stage_test_desktop
    stage_test_desktop(home, env)
    binaries = home / ".local/bin"
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    service = subprocess.Popen([binaries / "agent-graph-service"], env=env, stdout=subprocess.PIPE)
    driver = subprocess.Popen(["WebKitWebDriver", f"--port={port}"], env=env)
    try:
        assert service.stdout.readline().startswith(b"Ready")
        app = Desktop(port, binaries / "agent-graph")
        eventually(app.ready)
        launches = []
        for i in range(5):
            start = time.monotonic()
            app.launch()
            app.expect("Connected", "Dashboard", "Workflows")
            app.click("Workflows")
            eventually(lambda: app.evaluate("""
                return !!document.querySelector('.library-tools button.primary:enabled');
            """))
            launches.append(time.monotonic()-start)
            if i < 4:
                app.close()
        print("launch seconds", launches, flush=True)
        app.click("Dashboard")
        usage = idle(driver, service)
        print("client", usage, flush=True)
        app.close()
        service.terminate()
        service.wait(timeout=5)
        path = home / ".local/state/agent-graph/control.sock"
        path.unlink(missing_ok=True)
        pan, zoom, latency = asyncio.run(stress(app, path))
        print("Input milliseconds", dict(median=statistics.median(latency),
                                          p95=sorted(latency)[28], maximum=max(latency)))
        targets = {"launch": max(launches) < 2, "PSS": usage["Pss"] < 200,
                   "CPU": usage["cpu"] < 1, "pan": pan["fps"] >= 60,
                   "zoom": zoom["fps"] >= 60, "input": max(latency) < 100}
        if not all(targets.values()):
            raise SystemExit("Missed targets: " + ", ".join(k for k, ok in targets.items() if not ok))
    finally:
        for process in (driver, service):
            process.terminate()
            process.wait(timeout=5)
