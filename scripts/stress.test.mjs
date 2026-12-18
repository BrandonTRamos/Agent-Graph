import assert from "node:assert/strict";
import test from "node:test";
import { discover } from "./feature-tests/suites.mjs";

test("stress requires both schedules and rejects serialized, skipped and incomplete results", async () => {
  const schedules = await discover("stress", undefined, "a".repeat(40));
  assert.deepEqual(
    schedules.map((s) => s.ids),
    [["stress/v1/fixed"], ["stress/v1/generated"]],
  );
  const sample = {
    rss: 25 << 20,
    fds: 10,
    processes: 1,
    scratch: 4096,
    history: 4096,
    workspaces: 4096,
  };
  const cycle = {
    trace: [
      "writers",
      "queue",
      "approve",
      "edit",
      "parallel",
      "cancel-left",
      "late-ack",
      "drain",
      "restart",
      "verify",
      "restart",
      "reconnect",
    ],
    overlap: 5,
    branches: 2,
    writers: 2,
    waves: [6, 6, 6],
    events: 45,
    slowEvents: 21,
    durationMs: 1111,
    baseline: sample,
    settled: sample,
  };
  const result = {
    seed: "fixed",
    checks: 161,
    baseline: sample,
    peak: sample,
    cycles: [cycle, cycle, cycle],
    failures: [],
    orphaned: 0,
  };
  const run = (patch) => schedules[0].run(async () => JSON.stringify({ ...result, ...patch }));
  assert.deepEqual(await run({}), [["stress/v1/fixed", "passed"]]);
  assert.deepEqual(await run({ failures: ["slow watch"] }), [["stress/v1/fixed", "failed"]]);
  for (const patch of [
    { cycles: [] },
    { checks: 160 },
    { orphaned: 1 },
    { peak: {} },
    { seed: "wrong" },
    ...[
      { overlap: 1 },
      { writers: 1 },
      { events: 44 },
      { waves: [6, 6, 5] },
      { trace: [] },
      { settled: { ...sample, fds: 11 } },
    ].map((change) => ({ cycles: [cycle, cycle, { ...cycle, ...change }] })),
  ])
    await assert.rejects(run(patch));
});
