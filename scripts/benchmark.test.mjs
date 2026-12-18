import { createHash } from "node:crypto";
import { verify } from "./feature-tests/contract.mjs";
import assert from "node:assert/strict";
import test from "node:test";
import { evaluate } from "./feature-tests/benchmark.mjs";

function sample(index) {
  const client = ["agent-graph", "WebKitNetworkPr", "WebKitWebProces"].map(
    (name, pid) => ({
      name,
      pid: pid + 10,
      start: 100,
      ticks: index,
      Pss: 50000000,
      Rss: 120000000,
      fds: 20,
      threads: 4,
    }),
  );
  return {
    at: index * 5,
    client,
    service: { ...client[0], name: "agent-graph-ser", pid: 9 },
  };
}

function reference() {
  const input = (length) => Array(length).fill(25);
  const window = (duration, result) => ({
    duration,
    batches: duration * 5,
    streams: 20,
    ...result,
  });
  const motion = window(5, { frames: 325, changes: 300, elapsed: 5000 });
  return {
    build: "release-3 x11-no-dri3",
    baseline: { seconds: 2, cores: 0.2, cpu: 0, memory: 0 },
    seconds: 85,
    conditions: Array(84).fill({
      seconds: 1,
      cores: 1.5,
      cpu: 0.02,
      memory: 0,
    }),
    launches: [1.5, 1, 1, 1, 1],
    hz: 100,
    idle: Array.from({ length: 7 }, (_, i) => sample(i)),
    pan: { ...motion, mode: "pan" },
    zoom: { ...motion, mode: "zoom" },
    latency: window(4, { ms: input(30) }),
    redraw: window(3, { cards: 0 }),
    cycles: Array.from({ length: 5 }, (_, i) => ({
      cards: 500,
      display: [1280, 1024, 24, 1080, 740, 1],
      routes: 500,
      active: 20,
      replay: 2000 + i * 100,
      delivered: 2000 + i * 100,
      complete: true,
      settled: sample(i).client,
      settleSeconds: 2,
      input: window(1, { ms: input(8) }),
    })),
  };
}

test("controlled desktop reference qualifies only with complete observations", () => {
  const m = reference();
  assert.deepEqual(evaluate(m).failures, []);
  delete m.idle[4].client[1].Pss;
  assert.throws(() => evaluate(m));
});

test("one slow inspector response survives every faster sample", () => {
  const m = reference();
  m.latency.ms[1] = 100;
  assert.deepEqual(evaluate(m).failures, ["input"]);
});

test("each benchmark probe requires its own complete window", () => {
  const probes = ["pan", "zoom", "latency", "redraw", "input"];
  for (const target of probes) {
    const m = reference();
    const owner = target === "input" ? m.cycles[0] : m;
    delete owner[target];
    assert.throws(() => evaluate(m), `missing ${target}`);
    for (const source of probes) {
      if (source === target) continue;
      const other = source === "input" ? m.cycles[0].input : m[source];
      owner[target] = { ...other };
      assert.throws(() => evaluate(m), `${source} substituted for ${target}`);
    }
  }
});

test("a measured window cannot mix motion, input and redraw evidence", () => {
  for (const field of ["pan", "zoom", "latency", "redraw"]) {
    const m = reference();
    const other = field === "redraw" ? m.pan : m.redraw;
    m[field] = { ...other, ...m[field] };
    assert.throws(() => evaluate(m), field);
  }
  const m = reference();
  m.cycles[4].input.mode = "zoom";
  assert.throws(() => evaluate(m));
});

test("changed frames must meet both motion budgets independently", () => {
  const m = reference();
  m.pan.changes = 299;
  m.zoom.changes = 325;
  assert.deepEqual(evaluate(m).failures, ["pan"]);
  m.pan.changes = 300;
  m.zoom.changes = 299;
  assert.deepEqual(evaluate(m).failures, ["zoom"]);
});

test("an underloaded producer cannot certify responsive input", () => {
  const m = reference();
  m.latency.batches = 10;
  assert.throws(() => evaluate(m));
  m.latency.batches = 20;
  m.latency.streams = 19;
  assert.throws(() => evaluate(m));
});

test("invalid display or mid-run contention makes measurements inconclusive", () => {
  const m = reference();
  m.cycles[2].display[0] = 800;
  assert.throws(() => evaluate(m));
  const busy = reference();
  busy.conditions[40] = { ...busy.conditions[40], cores: 6 };
  assert.throws(() => evaluate(busy), { benchmarkSetup: "contention" });
});

test("Replay loss is a regression and missing cycles are inconclusive", () => {
  const m = reference();
  m.cycles[3].replay--;
  assert.deepEqual(evaluate(m).failures, ["events"]);
  m.cycles.pop();
  assert.throws(() => evaluate(m));
});

test("one retained resource spike cannot be cancelled by later cleanup", () => {
  const m = reference();
  m.cycles[1].settled[2].Pss += 150000000;
  m.cycles[1].settled[2].Rss += 150000000;
  m.cycles[1].settled[2].fds += 10;
  assert.deepEqual(evaluate(m).failures, ["retained"]);
});

test("Command verification recomputes budgets from raw evidence", () => {
  const hash = createHash("sha256")
    .update(
      "scripts/smoke.sh --benchmark#startup+idle+pan+zoom+input+redraw+cycles+replay",
    )
    .digest("hex");
  const plan = {
    nonce: "trial",
    context: { head: "b".repeat(40) },
    expected: { benchmark: [hash] },
  };
  const group = {
    name: "benchmark",
    expected: [hash],
    executed: [hash],
    failed: [],
    passed: [hash],
    ignored: [],
    skipped: [],
    status: "PASS",
    exit: 0,
    signal: null,
    durationMs: 90000,
    measurements: reference(),
  };
  const report = () =>
    verify(
      plan,
      JSON.stringify({
        nonce: plan.nonce,
        context: plan.context,
        groups: [group],
      }),
    );
  assert.equal(report(), 0);
  group.measurements.zoom = { ...group.measurements.pan };
  assert.equal(report(), 78);
  group.measurements = reference();
  for (const mode of ["pan", "zoom"]) {
    delete group.measurements[mode].mode;
    assert.equal(report(), 78);
    group.measurements = reference();
  }
  const { pan, zoom } = group.measurements;
  Object.assign(group.measurements, { pan: zoom, zoom: pan });
  assert.equal(report(), 78);
  group.measurements = reference();
  group.measurements.launches[0] = 2;
  assert.equal(report(), 78);
  Object.assign(group, { status: "FAIL", exit: 1, failed: [hash], passed: [] });
  assert.equal(report(), 42);
  group.measurements.launches[0] = 1;
  assert.equal(report(), 78);
  group.measurements.idle.at(-1).client[0].ticks = 30;
  assert.equal(report(), 42);
  group.measurements = reference();
  for (const sample of group.measurements.idle)
    sample.client[0].Pss = 100000000;
  assert.equal(report(), 42);
  delete group.measurements;
  assert.equal(report(), 78);
});
