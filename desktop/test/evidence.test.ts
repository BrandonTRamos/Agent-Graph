import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { atEvent } from "../src/replayState.ts";
import { evidence, visibleActivity, visibleRun } from "../src/evidence.ts";
import type { Run, Activity } from "../src/service";

test("a reconnect hides only the restricted Attempt in the matching Iteration", () => {
  const step = {
    id: "write",
    attempts: [
      { number: 1, iteration: 1 },
      { number: 1, iteration: 2, visibility: "restricted" },
      { number: 2, iteration: 2 },
    ],
  };
  const run = { id: 4, steps: [step] } as Run;
  const event = {
    runId: 4,
    stepId: "write",
    iteration: 2,
    attempt: 1,
  } as Activity;
  const prior = { ...event, iteration: 1 };
  const retry = { ...event, attempt: 2 };
  assert.deepEqual(
    visibleActivity(run, [
      prior,
      event,
      retry,
      { ...prior, runId: 3 },
      { ...prior, stepId: "deleted" },
    ]),
    [prior, retry],
  );
  assert.deepEqual(visibleActivity({ ...run, steps: [] }, [prior]), []);
});

const collection = (): Run =>
  JSON.parse(
    readFileSync(
      new URL("fixtures/runs/collection.json", import.meta.url),
      "utf8",
    ),
  ).run;

test("a Run that withholds nothing keeps its Steps and definition as they are", () => {
  const run = collection();
  const seen = visibleRun(run);
  assert.deepEqual(seen, run);
  assert.equal(seen.steps, run.steps);
  assert.equal(seen.snapshot, run.snapshot);
});

test("a slash in the ID of an item does not uncover a withheld Step or path", () => {
  const run = collection();
  const [first, second, third] = run.steps[0].parallel!.branches;
  first.id = "apps/api";
  second.id = "apps/ui";
  third.waitingFor = [{ branchId: "apps/ui", milestone: "done" }];
  const merge = first.steps.find((s) => s.id === "merge")!;
  Object.assign(merge, { visibility: "restricted" });
  Object.assign(second, { visibility: "restricted" });
  const seen = visibleRun(run);
  const branches = seen.steps[0].parallel!.branches;
  const defined = seen.snapshot!.definition.steps![0] as unknown as {
    parallel: { steps: { id: string; visibility?: string }[] };
  };
  for (const { steps } of [defined.parallel, ...branches])
    assert.deepEqual(
      steps.filter((s) => "visibility" in s).map((s) => s.id),
      ["merge"],
    );
  assert.equal(branches[2].waitingFor[0].branchId, "a restricted branch");
});

test("evidence preserves empty and false values while masking nested secrets", () => {
  assert.equal(evidence(undefined), "Unavailable");
  assert.equal(evidence(""), "Empty string");
  assert.equal(evidence([]), "Empty list");
  assert.equal(evidence({}), "Empty object");
  assert.deepEqual(
    JSON.parse(
      evidence({
        ok: false,
        count: 0,
        message: "Bearer example",
        absent: null,
        headers: [{ api_key: "dummy" }, { sensitive: true, detail: "private" }],
        result: { visibility: "restricted", data: "hidden" },
      }),
    ),
    {
      ok: false,
      count: 0,
      message: "Bearer [Redacted]",
      absent: null,
      headers: [{ api_key: "[Redacted]" }, "[Redacted]"],
      result: "[Redacted]",
    },
  );
});

test("Replay requires a visible matching completion before revealing a result", () => {
  const attempt = {
    number: 1,
    status: "succeeded",
    finishedAt: 10,
    outputs: { ok: false },
  };
  const run = (changes = {}) =>
    ({
      id: 4,
      status: "succeeded",
      finishedAt: 10,
      steps: [{ id: "write", attempts: [{ ...attempt, ...changes }] }],
    }) as Run;
  const start = {
    runId: 4,
    stepId: "write",
    attempt: 1,
    kind: "stepStarted",
    at: 10,
    seq: 1,
  } as Activity;
  const end: Activity = { ...start, kind: "stepSucceeded", seq: 2 };
  const result = (source: Run, events = [start, end]) =>
    atEvent(source, events).steps[0].attempts[0].outputs;
  assert.equal(result(run(), [start]), undefined);
  assert.deepEqual(result(run()), { ok: false });
  assert.equal(result(run({ finishedAt: 11 })), undefined);
  assert.equal(result(run({ number: 2 })), undefined);
  assert.equal(result(run({ visibility: "restricted" })), undefined);
  assert.equal(atEvent(run(), []).status, "running");
});

test("Replay drops withdrawn history while retaining public siblings and masking nested evidence", () => {
  const attempt = { number: 1, finishedAt: 10, status: "succeeded" };
  const completed = (stepId: string, seq: number) =>
    ({
      runId: 9,
      stepId,
      attempt: 1,
      kind: "stepSucceeded",
      seq,
      at: 10,
    }) as Activity;
  const history = [completed("first", 1), completed("second", 2)];
  const frame = (sensitive: boolean) => {
    const run = {
      id: 9,
      steps: [
        {
          id: "first",
          attempts: [{ ...attempt, sensitive, outputs: { text: "withdrawn" } }],
        },
        {
          id: "second",
          attempts: [
            {
              ...attempt,
              outputs: {
                rows: [
                  "permitted",
                  { visibility: "restricted", text: "planted-hidden" },
                  "GH_TOKEN=planted-private",
                ],
              },
            },
          ],
        },
      ],
    } as Run;
    const events = visibleActivity(run, history);
    const replay = atEvent(run, events);
    return { events, text: evidence(replay.steps) };
  };
  const before = frame(false);
  assert.match(before.text, /withdrawn/);
  assert.doesNotMatch(before.text, /planted-/);
  const after = frame(true);
  assert.deepEqual(after.events, [history[1]]);
  assert.match(after.text, /permitted/);
  assert.match(after.text, /GH_TOKEN=\[Redacted\]/);
  assert.doesNotMatch(after.text, /withdrawn|planted-/);
});
