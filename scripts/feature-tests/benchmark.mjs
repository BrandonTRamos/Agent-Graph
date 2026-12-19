import { deepStrictEqual, ok } from "node:assert";
import { createHash } from "node:crypto";

const id =
  "scripts/smoke.sh --benchmark#startup+idle+pan+zoom+input+redraw+cycles+replay";
export const benchmark = {
  ids: [id],
  async run(command) {
    const text = await command(
      ["sh", "scripts/smoke.sh", "--benchmark"],
      [0, 1, 78],
    );
    const lines = text.trimEnd().split("\n");
    const setup = /^Benchmark unavailable (lock|renderer|contention)$/.exec(
      lines.at(-1),
    );
    if (setup) throw Object.assign(Error(), { benchmarkSetup: setup[1] });
    const records = lines.filter((line) => line.startsWith("Benchmark "));
    ok(records.length === 1);
    this.measurements = JSON.parse(records[0].slice(10));
    const { failures } = evaluate(this.measurements);
    const result = failures.length ? "failed" : "passed";
    ok(
      lines.filter((line) => line.startsWith("Installed benchmark ")).length ===
        1,
    );
    ok(lines.at(-1) === "Installed benchmark " + result);
    return [[id, result]];
  },
};

export function verifiedBenchmark(group) {
  const hash = createHash("sha256").update(id).digest("hex");
  deepStrictEqual(group.expected, [hash]);
  ok(group.durationMs >= group.measurements.seconds * 1000);
  const { failures } = evaluate(group.measurements);
  return group.failed.length === Number(failures.length > 0);
}

function safeInteger(n, min = 0) {
  ok(Number.isSafeInteger(n) && n >= min);
  return n;
}

function tree(rows) {
  const total = { Pss: 0, Rss: 0, ticks: 0, fds: 0, threads: 0 };
  const members = [];
  for (const row of rows) {
    members.push([safeInteger(row.pid, 1), safeInteger(row.start, 1), row.name]);
    for (const key of Object.keys(total))
      total[key] += safeInteger(row[key], key === "ticks" ? 0 : 1);
    ok(row.Pss <= row.Rss);
  }
  ok(new Set(rows.map((r) => r.pid)).size === rows.length);
  for (const name of ["agent-graph", "WebKitNetworkPr", "WebKitWebProces"])
    ok(rows.some((row) => row.name === name));
  return { ...total, members };
}

export function evaluate(m) {
  const failures = [];
  const check = (name, pass) => {
    if (!pass) failures.push(name);
  };
  function quiet(s, before) {
    for (const n of [s.seconds, s.cores, s.cpu, s.memory])
      ok(Number.isFinite(n) && n >= 0);
    ok(s.seconds >= (before ? 2 : 1) && s.seconds <= (before ? 3 : 1.5));
    if (s.cores > (before ? 1 : 3) || s.cpu > 0.05 || s.memory > 0.001)
      throw Object.assign(Error(), { benchmarkSetup: "contention" });
    return s.seconds;
  }
  quiet(m.baseline, true);
  const observed = m.conditions.reduce((n, s) => n + quiet(s, false), 0);
  ok(Number.isFinite(m.seconds) && m.seconds >= 60 && m.seconds <= 300);
  ok(m.seconds >= observed && m.seconds - observed < 1.5);
  ok(m.build === "release-3 x11-no-dri3");
  ok(
    m.launches.length === 5 &&
      m.launches.every((n) => Number.isFinite(n) && n > 0),
  );
  check("startup", Math.max(...m.launches) < 2);
  ok(m.idle.length === 7 && m.idle[0].at === 0);
  const samples = m.idle.map(({ at, client, service }, i) => {
    ok(Number.isFinite(at) && service.name === "agent-graph-ser");
    ok(safeInteger(service.pid, 1) === m.idle[0].service.pid);
    ok(safeInteger(service.start, 1) === m.idle[0].service.start);
    ok(safeInteger(service.Rss, 1) >= safeInteger(service.Pss, 1));
    safeInteger(service.ticks);
    ok(!client.some((r) => r.pid === service.pid));
    if (i) {
      const interval = at - m.idle[i - 1].at;
      ok(interval >= 5 && interval <= 6);
    }
    return tree(client);
  });
  samples.forEach((row, i) => {
    deepStrictEqual(row.members, samples[0].members);
    if (i)
      m.idle[i].client.forEach((r, j) =>
        ok(r.ticks >= m.idle[i - 1].client[j].ticks),
      );
  });
  const mean = (key) => samples.reduce((sum, x) => sum + x[key], 0) / 7 / 1e6;
  const pss = mean("Pss");
  const rss = mean("Rss");
  const cpu =
    (100 * (samples.at(-1).ticks - samples[0].ticks)) /
    safeInteger(m.hz, 1) /
    m.idle.at(-1).at;
  check("memory", pss < 200);
  check("cpu", cpu < 1);
  ok(m.cycles.length === 5);
  for (const c of m.cycles) {
    deepStrictEqual(c.display, [1280, 1024, 24, 1080, 740, 1]);
    ok(c.cards === 500 && c.routes === 500 && c.active === 20);
  }
  // Compare every settled tree with the first warm close. Never average
  // away a transient leak. See docs/desktop-benchmark.md for calibration.
  const retained = m.cycles.map((c) => {
    ok(
      Number.isFinite(c.settleSeconds) &&
        c.settleSeconds >= 2 &&
        c.settleSeconds < 3,
    );
    return tree(c.settled);
  });
  const first = retained[0];
  for (const r of retained) deepStrictEqual(r.members, first.members);
  check(
    "retained",
    retained.every(
      (r) =>
        r.Pss <= Math.min(first.Pss + 120e6, 440e6) &&
        r.Rss <= Math.min(first.Rss + 120e6, 610e6) &&
        r.threads <= Math.min(first.threads + 4, 80) &&
        r.fds <= Math.min(first.fds + 3, 96),
    ),
  );
  const windows = [
    m.pan,
    m.zoom,
    m.latency,
    m.redraw,
    ...m.cycles.map((c) => c.input),
  ];
  const rates = windows.map(({ duration, streams, batches }, i) => {
    ok(Number.isFinite(duration) && duration >= ([5, 5, 2.9, 3][i] ?? 0.7));
    ok(streams === 20 && Math.abs(safeInteger(batches, 3) - duration * 5) <= 1.1);
    return (streams * batches) / duration;
  });
  let previous = 0;
  for (const [i, c] of m.cycles.entries()) {
    const required = i
      ? c.input.batches
      : windows.slice(0, 5).reduce((n, w) => n + w.batches, 0);
    ok(
      safeInteger(c.delivered) % 20 === 0 && c.delivered - previous >= required * 20,
    );
    ok(typeof c.complete === "boolean");
    previous = c.delivered;
  }
  check(
    "events",
    m.cycles.every((c) => safeInteger(c.replay) === c.delivered && c.complete),
  );
  // A single recording must describe only the probe that produced it.
  function windowFields(window, ...fields) {
    deepStrictEqual(
      Object.keys(window).sort(),
      ["duration", "streams", "batches", ...fields].sort(),
    );
  }
  windowFields(m.redraw, "cards");
  check("redraw", safeInteger(m.redraw.cards) === 0);
  const fps = {};
  for (const mode of ["pan", "zoom"]) {
    const { frames, changes, elapsed } = m[mode];
    windowFields(m[mode], "mode", "frames", "changes", "elapsed");
    ok(m[mode].mode === mode);
    ok(
      Number.isFinite(elapsed) &&
        elapsed >= 5000 &&
        safeInteger(changes) <= safeInteger(frames, 1),
    );
    ok(Math.abs(m[mode].duration * 1000 - elapsed) < 250);
    fps[mode] = (changes * 1000) / elapsed;
    check(mode, fps[mode] >= 60);
  }
  const inputs = [];
  function latency(window, n) {
    windowFields(window, "ms");
    ok(
      window.ms.length === n &&
        window.ms.every((x) => Number.isFinite(x) && x > 0),
    );
    ok(
      window.duration * 1000 >=
        window.ms.reduce((a, b) => a + b, 0) + 99 * (n - 1),
    );
    inputs.push(...window.ms);
  }
  latency(m.latency, 30);
  for (const c of m.cycles) latency(c.input, 8);
  ok(inputs.length === 70);
  inputs.sort((a, b) => a - b);
  const maximum = inputs.at(-1);
  check("input", maximum < 100);
  return {
    failures,
    pss,
    rss,
    cpu,
    fps,
    rates,
    median: (inputs[34] + inputs[35]) / 2,
    p95: inputs[66],
    maximum,
  };
}

// The standalone smoke command and both report verifiers use the same budgets.
export function summary(measurements) {
  const { failures, pss, rss, cpu, fps, median, p95, maximum } =
    evaluate(measurements);
  const { launches, cycles, pan, zoom } = measurements;
  return [
    "Desktop",
    "startupMs=" + launches.map((n) => (n * 1000).toFixed(1)).join(","),
    "pssMB=" + pss.toFixed(2),
    "rssMB=" + rss.toFixed(2),
    "cpuPercent=" + cpu.toFixed(3),
    "pan=" + pan.changes + "/" + pan.frames + "@" + fps.pan.toFixed(2),
    "zoom=" + zoom.changes + "/" + zoom.frames + "@" + fps.zoom.toFixed(2),
    "inputMsMedianP95Max=" +
      [median, p95, maximum].map((x) => x.toFixed(2)).join(","),
    "steps=" + cycles[0].cards,
    "streams=" + cycles[0].active,
    "events=" + cycles.at(-1).delivered,
    "eventsPerSec=" +
      [pan, zoom, measurements.latency, measurements.redraw]
        .map((w) => ((w.batches * w.streams) / w.duration).toFixed(1))
        .join(","),
    "seconds=" + measurements.seconds.toFixed(2),
    "miss=" + (failures.join(",") || "none"),
  ].join(" ");
}

if (import.meta.main) {
  try {
    let text = "";
    for await (const part of process.stdin) text += part;
    const m = JSON.parse(text);
    console.log(summary(m));
    process.exitCode = evaluate(m).failures.length ? 1 : 0;
  } catch (error) {
    if (error.benchmarkSetup === "contention")
      console.log("Benchmark unavailable contention");
    process.exitCode = 78;
  }
}
