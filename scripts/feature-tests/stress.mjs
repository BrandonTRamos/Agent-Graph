import { createHash } from "node:crypto";
import { join } from "node:path";
import { isDeepStrictEqual as equal } from "node:util";

const digest = (text) => createHash("sha256").update(text).digest("hex");
const id = (kind) => "stress/v1/" + kind;
const replay = (kind) => "node scripts/feature-tests.mjs --local stress " + kind;
const integer = (value, min) => Number.isSafeInteger(value) && value >= min;

export function trace(seed, index) {
  const order = ["queue", "approve", "edit", "parallel"];
  const rank = (op) => digest(seed + "/" + index + "/" + op);
  const generated = seed !== "fixed";
  if (generated) {
    const [first] = order.splice((parseInt(seed.slice(0, 2), 16) + index) % 4, 1);
    order.sort((a, b) => (rank(a) < rank(b) ? -1 : 1));
    order.unshift(first);
  }
  const right = generated && parseInt(rank("victim").slice(0, 2), 16) % 2;
  return [
    "writers",
    ...order,
    right ? "cancel-right" : "cancel-left",
    "late-ack",
    "drain",
    "restart",
    "verify",
    "restart",
    "reconnect",
  ];
}

// Regenerate the scheduled checkpoints independently of the worker. A partial
// measurement or a missed workload is inconclusive even if the worker exited 0.
export function verifiedStress(group, head) {
  const rows = group.schedules;
  if (!Array.isArray(rows) || rows.length !== group.expected.length) return false;
  return rows.every((row, i) => {
    const { kind, seed, peak, cycles, baseline, failures } = row;
    const identity = digest(id(kind));
    if (
      !["fixed", "generated"].includes(kind) ||
      group.expected[i] !== identity ||
      seed !== (kind === "fixed" ? "fixed" : head) ||
      row.replay !== replay(kind) ||
      row.checks !== 161 ||
      !Array.isArray(failures) ||
      !failures.every((name) => /^[a-z ]{1,32}$/.test(name)) ||
      group.failed.includes(identity) !== Boolean(failures.length) ||
      !Array.isArray(cycles) ||
      cycles.length !== 3 ||
      !integer(row.orphaned, 0)
    )
      return false;

    const samples = [baseline, ...cycles.flatMap((c) => [c.baseline, c.settled])];
    const limits = {
      rss: 128 << 20,
      fds: 64,
      processes: 16,
      scratch: 2 << 20,
      history: 4 << 20,
      workspaces: 8 << 20,
    };
    for (const [key, max] of Object.entries(limits)) {
      if (
        !integer(peak[key], 1) ||
        samples.some((s) => !integer(s[key], key === "workspaces" ? 0 : 1) || s[key] > peak[key]) ||
        (!failures.length && peak[key] > max)
      )
        return false;
    }
    if (!failures.length && (row.orphaned || samples.some((s) => s.processes !== 1))) return false;
    return cycles.every(
      (c, j) =>
        equal(c.trace, trace(seed, j)) &&
        integer(c.durationMs, 1) &&
        c.durationMs <= 45000 &&
        integer(c.events, 45) &&
        integer(c.slowEvents, 21) &&
        c.slowEvents < c.events &&
        c.writers === 2 &&
        c.branches === 2 &&
        integer(c.overlap, 5) &&
        equal(c.waves, [6, 6, 6]) &&
        (failures.length ||
          [baseline, c.baseline].every(
            (b) =>
              c.settled.rss <= b.rss + (16 << 20) &&
              c.settled.fds <= b.fds &&
              c.settled.scratch <= b.scratch + 4096,
          )),
    );
  });
}

export function stressSuites(head) {
  let built = false;
  return ["fixed", "generated"].map((kind) => {
    const schedule = { kind, replay: replay(kind) };
    return {
      ids: [id(kind)],
      schedule,
      async run(command) {
        if (!built) {
          await command([
            "cargo",
            "build",
            "--offline",
            "--locked",
            "-p",
            "agent-graph-service",
            "--bin",
            "agent-graph-service",
            "-j",
            "2",
          ]);
          built = true;
        }
        const binary = join(
          process.env.CARGO_TARGET_DIR ?? "target",
          "debug",
          "agent-graph-service",
        );
        const result = JSON.parse(
          await command(
            ["python3", "-IB", "scripts/stress/run.py", binary, kind === "fixed" ? kind : head],
            [0, 1],
            undefined,
            60000,
          ),
        );
        Object.assign(schedule, result, { kind, replay: replay(kind) });
        const failed = result.failures.length > 0;
        const expected = [digest(id(kind))];
        if (
          !verifiedStress({ schedules: [schedule], expected, failed: failed ? expected : [] }, head)
        )
          throw Error("incomplete stress");
        return [[id(kind), failed ? "failed" : "passed"]];
      },
    };
  });
}

// The isolated launcher discards private files. Preserve the workload and
// high-water marks using only checked labels and integer measurements.
export function stressSummary(schedule) {
  const { seed, cycles, peak, replay } = schedule;
  const metrics = (sample) =>
    ["rss", "fds", "processes", "scratch", "history", "workspaces"]
      .map((key) => sample[key])
      .join("/");
  return [
    "Stress",
    "seed=" + seed,
    "peak=" + metrics(peak),
    ...cycles.map((c) =>
      [
        c.trace.join(","),
        c.durationMs + "ms",
        "overlap=" + c.overlap,
        "events=" + c.events,
        "settled=" + metrics(c.settled),
      ].join(" "),
    ),
    replay,
  ].join(" ");
}
