"""Measure the installed release client. Run via scripts/smoke.sh --benchmark."""
import asyncio
import json
import os
from pathlib import Path
import socket
import subprocess
import threading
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
    return dict(pid=pid, start=int(fields[19]), threads=int(fields[17]),
                fds=len(os.listdir(proc / "fd")), name=(proc / "comm").read_text().strip(),
                ticks=int(fields[11]) + int(fields[12]), **memory)


def children(pid):
    for file in Path(f"/proc/{pid}/task").glob("*/children"):
        for child in file.read_text().split():
            yield int(child)
            yield from children(child)


def client(driver):
    return [resources(pid) for pid in sorted(children(driver.pid))]


def idle(driver, service):
    time.sleep(5)
    samples = []
    start = time.monotonic()
    for i in range(7):
        if i:
            time.sleep(5)
        samples.append(dict(at=time.monotonic()-start if i else 0,
                            client=client(driver), service=resources(service.pid)))
    return samples


def counters():
    # Host-wide, including other PID namespaces. CPU excludes idle and iowait.
    cpu = Path("/proc/stat").read_text().splitlines()[0].split()
    ticks = sum(int(cpu[i]) for i in (1, 2, 3, 6, 7, 8))
    def stalls(kind):
        line = Path("/proc/pressure", kind).read_text().splitlines()[0]
        return int(line.split("total=")[1])
    return time.monotonic(), ticks, stalls("cpu"), stalls("memory")


def interval(before):
    now = counters()
    elapsed, busy, cpu, memory = [v-u for u, v in zip(before, now)]
    return now, dict(seconds=elapsed, cores=busy/os.sysconf("SC_CLK_TCK")/elapsed,
                     cpu=cpu/1e6/elapsed, memory=memory/1e6/elapsed)


def observe(stop, samples, start):
    while not stop.wait(1):
        start, sample = interval(start)
        samples.append(sample)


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
function position() {
    const matrix = new DOMMatrix(world.style.transform);
    return mode === 'pan' ? matrix.e : matrix.a;
}
let previous = position(), frames = 0, changes = 0;
let start = performance.now();
if (mode === 'pan')
    stage.dispatchEvent(new PointerEvent('pointerdown', {...options, button:0, buttons:1}));
function update() {
    const elapsed = performance.now() - start;
    const current = position();
    if (current !== previous) changes++;
    previous = current;
    if (elapsed >= 5000) {
        if (mode === 'pan') stage.dispatchEvent(new PointerEvent('pointerup', options));
        done({mode, elapsed, frames, changes});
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
setTimeout(() => done({cards: globalThis.agentGraphRenders.cards - before}), 3000);
"""

LATENCY = """
const n = arguments[0], done = arguments[1], samples = [];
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
            if (samples.length === n) done({ms:samples});
            else setTimeout(select, 100);
        });
    }
    requestAnimationFrame(check);
}
select();
"""


GRAPH = """
const cards=[...document.querySelectorAll('.cv-world [data-card]:not([data-role=start])')];
return {
    display:[screen.width,screen.height,screen.colorDepth,innerWidth,innerHeight,devicePixelRatio],
    cards:cards.filter((c,i) => c.offsetWidth && c.querySelector('.cv-body') &&
        c.dataset.card === (i<20 ? 'Agent ' : 'Step ')+i).length,
    active:cards.filter(c => c.dataset.state==='running').length,
    routes:document.querySelectorAll('.cv-world [data-edge] .cv-route[d]').length
};
"""

# Inspect all 20 histories in the installed UI at a fixed producer frontier.
# Counts alone cannot detect a lost message replaced by a duplicate.
HISTORY = """
const batches=arguments[0], done=arguments[1];
let i=0;
function select() {
    const name='Agent '+i;
    document.querySelector('[data-card="'+name+'"] .cv-body').click();
    function inspect() {
        if(document.querySelector('aside h1')?.innerText!==name)
            return requestAnimationFrame(inspect);
        const rows=[...document.querySelectorAll('[aria-label=Timeline] article')];
        if (rows.length!==batches || rows.some((r,b)=>
            Number(r.dataset.seq)!==b*20+i+1 || !r.innerText.endsWith('Update '+i+'/'+b)))
            return done(false);
        if (++i===20) done(true);
        else select();
    }
    requestAnimationFrame(inspect);
}
select();
"""


async def stress(app, driver, path, record):
    steps = [step(f"Agent {i}", "running") if i < 20 else
             dict(id=f"Step {i}", attempts=[], host="linux-01") for i in range(500)]
    graph = run(184, "Bench", "Stream load", "running", steps)
    connections = asyncio.Queue()
    batches = []

    async def watch(ws):
        request = json.loads(await ws.recv())
        if request == {"op": "projects"}:
            await ws.send(json.dumps({"projects": []}))
        else:
            await connections.put((ws, request))
        await ws.wait_closed()

    async def script(body, *args):
        return await asyncio.to_thread(app.call, app.session + "/execute/async",
                                       {"script": body, "args": args})

    async def send():
        batch = len(batches)
        events = [event(batch*20+i+1, f"Agent {i}", f"Update {i}/{batch}", kind="agentMessage")
                  for i in range(20)]
        await ws.send(json.dumps(dict(cursor=events[-1]["seq"], runs=[graph], events=events)))
        batches.append((time.monotonic(), len({e["stepId"] for e in events})))

    async def produce():
        deadline = time.monotonic()
        while True:
            await send()
            deadline += 0.2
            await asyncio.sleep(max(0, deadline-time.monotonic()))

    async def measure(body, *args):
        start = time.monotonic()
        before = len(batches)
        result = await script(body, *args)
        sent = batches[before:]
        result.update(duration=time.monotonic()-start, batches=len(sent),
                      streams=min(streams for _, streams in sent))
        await asyncio.to_thread(app.expect, f"Update 0/{len(batches)-1}")
        return result

    # Match the service's text-only Watch. The websockets default keepalive
    # would inject a binary Ping into the stream twenty seconds into the test.
    async with unix_serve(watch, path=path, ping_interval=None, close_timeout=0.2):
        await asyncio.to_thread(app.launch)
        ws, request = await asyncio.wait_for(connections.get(), 10)
        assert request == {"op": "watch", "after": 0}
        record["cycles"] = []
        for index in range(5):
            producer = asyncio.create_task(produce())
            try:
                await asyncio.to_thread(app.expect, "Stream load")
                await asyncio.to_thread(app.click, "Stream load")
                await asyncio.to_thread(app.expect, "500 complete", "Update 0/", "Agent 0")
                await asyncio.to_thread(eventually, lambda: app.evaluate(
                    "return !!document.querySelector('[data-card] .cv-body')"))
                cycle = await asyncio.to_thread(app.evaluate, GRAPH)
                if index == 0:
                    record["pan"] = await measure(MOTION, "pan")
                    record["zoom"] = await measure(MOTION, "zoom")
                    record["latency"] = await measure(LATENCY, 30)
                    record["redraw"] = await measure(REDRAWS)
                cycle["input"] = await measure(LATENCY, 8)
            finally:
                producer.cancel()
                try:
                    await producer
                except asyncio.CancelledError:
                    pass
            await asyncio.to_thread(app.expect, f"Update 0/{len(batches)-1}")
            cycle["delivered"] = len(batches)*20
            cycle["complete"] = await script(HISTORY, len(batches))
            await asyncio.to_thread(app.click, "Replay")
            cycle["replay"] = app.evaluate("""
                return Number(document.querySelector('[aria-label="Replay to event"]').max)+1
            """)
            await asyncio.to_thread(app.click, "Close tab 184")
            await asyncio.to_thread(app.expect, "Connected", "Active runs")
            assert not app.evaluate("return !!document.querySelector('.cv-world,[aria-label=\"Run tab 184\"]')")
            closed = time.monotonic()
            await asyncio.sleep(2)
            cycle["settleSeconds"] = time.monotonic() - closed
            cycle["settled"] = client(driver)
            record["cycles"].append(cycle)
            assert connections.empty() and not ws.closed
        await asyncio.to_thread(app.close)


def installed(home, record):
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
        binary = binaries / "agent-graph"
        record["build"] = subprocess.check_output([binary, "--benchmark-build"], env=env,
                                                   text=True, timeout=5).strip()
        if record["build"] != "release-3 x11-no-dri3":
            unavailable("renderer")
        app = Desktop(port, binary, driver.pid)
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
        record["launches"] = launches
        app.click("Dashboard")
        record["idle"] = idle(driver, service)
        app.close()
        service.terminate()
        service.wait(timeout=5)
        path = home / ".local/state/agent-graph/control.sock"
        path.unlink(missing_ok=True)
        asyncio.run(stress(app, driver, path, record))
        assert not list(children(driver.pid))
    finally:
        for process in (driver, service):
            process.terminate()
            process.wait(timeout=5)


def unavailable(reason):
    print("Benchmark unavailable", reason, flush=True)
    raise SystemExit(78)


def benchmark(home):
    if any(k.startswith(("WEBKIT_", "LIBGL_", "GALLIUM_", "MESA_", "__EGL_"))
           for k in os.environ):
        unavailable("renderer")
    before = counters()
    time.sleep(2)
    start, baseline = interval(before)
    if baseline["cores"] > 1 or baseline["cpu"] > .05 or baseline["memory"] > .001:
        unavailable("contention")
    record = dict(hz=os.sysconf("SC_CLK_TCK"), baseline=baseline, conditions=[])
    stop = threading.Event()
    observer = threading.Thread(target=observe, args=(stop, record["conditions"], start))
    observer.start()
    try:
        installed(home, record)
    finally:
        stop.set()
        observer.join()
    record["seconds"] = time.monotonic()-start[0]
    encoded = json.dumps(record, separators=(",", ":"), allow_nan=False)
    print("Benchmark", encoded, flush=True)
    result = subprocess.run(["node", "scripts/feature-tests/benchmark.mjs"],
                            input=encoded, text=True, timeout=5)
    if result.returncode == 1:
        print("Installed benchmark failed", flush=True)
        raise SystemExit(1)
    if result.returncode:
        raise SystemExit(78)
