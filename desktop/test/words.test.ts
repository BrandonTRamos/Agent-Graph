// What the dashboard and the Run page say about a Run: recorded Run in,
// words out.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";
import { atEvent } from "../src/replayState.ts";
import { ago, projectLabels, summarize } from "../src/words.ts";
import type { Activity, Run } from "../src/service";
import { Recorder, reviewRunning, splitVerdict } from "./runs.ts";

const repo = join(import.meta.dirname, "../..");
const load = (path: string) =>
  JSON.parse(readFileSync(join(repo, path), "utf8"));
const story = { definition: load("docs/design/workflow-editor.workflow.json") };
const frame = (name: string): { run: Run; events: Activity[] } =>
  load(`desktop/test/fixtures/runs/${name}.json`);

const say = ({ run, events }: { run: Run; events: Activity[] }) => {
  const { activity, pass, progress } = summarize(run, events);
  return { activity, pass, progress };
};
// The same Run in Replay, at the event with this seq.
const replay = (
  { run, events }: { run: Run; events: Activity[] },
  seq = Infinity,
) => {
  const shown = events.filter((e) => e.seq <= seq);
  return say({ run: atEvent(run, shown), events: shown });
};
// The seq of the first event that matches.
const seqOf = (events: Activity[], matches: (e: Activity) => boolean) =>
  events.find(matches)!.seq;

const at = (pass: number, id: string) => ["fix", pass, id];
const approve = {
  report: { verdict: "approve", rationale: "Fine", findings: [] },
};

test("parallel reviewers are named while they review", () => {
  const r = reviewRunning(story);
  const both = {
    activity: "Codex and Claude are reviewing the fix.",
    pass: undefined,
    progress: "2 of 6 steps done",
  };
  assert.deepEqual(say(r), both);
  assert.deepEqual(replay(r), both);
  r.reviewer(at(1, "review"), 1, "reviewerFinished", approve);
  assert.equal(say(r).activity, "Codex is reviewing the fix; Claude approved.");
});

test("a split verdict sends the Loop into a second pass and says why", () => {
  const r = splitVerdict(story);
  const second = {
    activity: "Running Implement fix.",
    pass: "Fix · Pass 2 of 5. Changes requested. Return to Implement fix for pass 2.",
    progress: "0 of 6 steps done",
  };
  assert.deepEqual(say(r), second);
  assert.deepEqual(replay(r), second);
  // Without a recorded reason, the verdict that routed back tells it.
  const bare = structuredClone({ run: r.run, events: r.events });
  for (const e of bare.events) if (e.kind === "routed") delete e.reason;
  assert.equal(say(bare).pass, "Fix · Pass 2 of 5. Changes requested.");
  for (const e of bare.events) if (e.kind === "reviewFinished") delete e.result;
  assert.equal(
    say(bare).pass,
    "Fix · Pass 2 of 5. Sent back by Evaluate reviews.",
  );
});

test("Replay tells only what was known at each event", () => {
  const r = splitVerdict(story);
  const { events } = r;
  const tests = seqOf(
    events,
    (e) => e.kind === "stepStarted" && e.callPath?.at(-1)?.stepId === "tests",
  );
  assert.deepEqual(replay(r, tests), {
    activity: "Running Run tests.",
    pass: undefined,
    progress: "1 of 6 steps done",
  });
  const claude = seqOf(
    events,
    (e) => e.kind === "reviewerFinished" && e.reviewerIndex === 1,
  );
  assert.equal(
    replay(r, claude).activity,
    "Codex is reviewing the fix; Claude approved.",
  );
  const second = seqOf(events, (e) => e.kind === "loopEvaluated");
  for (const e of events.filter((e) => e.seq <= second)) {
    const { activity, pass } = replay(r, e.seq);
    assert.equal(pass, undefined, "event " + e.seq);
    if (e.seq < claude) assert.doesNotMatch(activity, /approved|requested/);
  }
});

test("a failed Run names the Step where it stopped and the recorded reason", () => {
  const dead = frame("dead");
  for (const words of [say(dead), replay(dead)])
    assert.deepEqual(words, {
      activity:
        'Stopped at Oops. Step oops.outputs: "n" is a required property.',
      pass: undefined,
      progress: undefined,
    });
  // Nothing is made up for a failure without a recorded reason.
  const r = new Recorder(5, "Bare", {
    definition: { name: "Bare", steps: [{ id: "runTests" }] },
  });
  r.start("runTests").finish(["runTests"], "failed");
  r.run.status = "failed";
  assert.equal(say(r).activity, "Stopped at Run tests.");
  // Long output is cut to its first line, masked before it is cut.
  r.run.steps[0].attempts[0].error =
    "x".repeat(150) +
    " token=planted-private-value" +
    "y".repeat(60) +
    "\nmore";
  assert.doesNotMatch(say(r).activity, /planted|more/);
  assert.match(say(r).activity, /…$/);
});

test("a repaired failure is not where a later failure stopped", () => {
  const r = new Recorder(5, "Repaired", {
    definition: { name: "R", steps: [{ id: "publish" }, { id: "check" }] },
  });
  r.start("check").finish(["check"], "failed").wait(5);
  r.start("publish").finish(["publish"], "failed");
  r.run.status = "failed";
  assert.equal(say(r).activity, "Stopped at Publish.");
});

test("a rejected approval stops the Run before its Step", () => {
  const { run, events } = frame("gate");
  const rejected = {
    ...events.at(-1)!,
    seq: 99,
    kind: "rejected",
    callPath: undefined,
    reason: "Not on a Friday",
  } as Activity;
  const stopped = {
    run: { ...run, status: "failed" as const, authorization: undefined },
    events: [...events, rejected],
  };
  assert.equal(
    say(stopped).activity,
    "Stopped before Check. Approval rejected: Not on a Friday.",
  );
});

test("a pending decision says what is being decided", () => {
  const gate = frame("gate");
  assert.equal(
    say(gate).activity,
    "Waiting for your decision: Let Check proceed?",
  );
  assert.match(say(gate).pass!, /^Repeat · Pass 2 of 5\./);
  assert.equal(
    replay(gate).activity,
    "Waiting for your decision: Let Check proceed?",
  );
  const ask = (kind: string, detail = "") =>
    say({
      ...gate,
      run: {
        ...gate.run,
        authorization: {
          pending: { kind, detail, stepId: "repeat", id: "1", changes: [] },
        } as never,
      },
    }).activity;
  assert.equal(ask("start"), "Waiting for your decision: Start this Run?");
  assert.equal(
    ask("fullAccess"),
    "Waiting for your decision: Allow Full access for Repeat?",
  );
  // A Step the snapshot withholds is not named.
  const withheld = structuredClone(gate);
  Object.assign(withheld.run.snapshot!.definition.steps![0], {
    visibility: "restricted",
  });
  for (const words of [say(withheld), replay(withheld)])
    assert.equal(
      words.activity,
      "Waiting for your decision: Approve or reject?",
    );
});

test("a Loop at its limit says so", () => {
  const pause = frame("pause");
  for (const words of [say(pause), replay(pause)])
    assert.equal(
      words.activity,
      "Spin reached its limit of 2 passes. Extend it or cancel the Run.",
    );
});

test("a paused or cancelled Run names the Step it stands at", () => {
  const r = splitVerdict(story);
  r.run.status = "paused";
  assert.equal(say(r).activity, "Paused at Implement fix.");
  const cancel = frame("cancel");
  for (const words of [say(cancel), replay(cancel)])
    assert.equal(words.activity, "Cancelled at Hold.");
});

test("Parallel Branches are counted by their Step", () => {
  const parallel = frame("parallel");
  const { activity } = say(parallel);
  assert.equal(activity, "Batch is running 2 of 4 branches.");
  assert.equal(replay(parallel).activity, activity);
  // A hidden branch is not told by the total.
  const run = structuredClone(parallel.run);
  Object.assign(run.steps[0].parallel!.branches[1], {
    visibility: "restricted",
  });
  const some = say({ ...parallel, run });
  assert.equal(some.activity, "Batch is running 2 branches.");
  assert.match(some.progress!, /^\d+ steps? done$/);
});

test("older Runs without a complete definition count what is done", () => {
  const attempt = (status: string) => ({
    number: 1,
    status,
    startedAt: 0,
    finishedAt: status === "running" ? null : 2000,
    output: null,
  });
  const run = {
    id: 9,
    coordinator: "linux-01",
    startedAt: 0,
    finishedAt: null,
    remainingEffects: null,
    status: "running",
    steps: [
      { id: "build", host: "a", attempts: [attempt("succeeded")] },
      { id: "runTests", host: "a", attempts: [attempt("running")] },
      { id: "ship", host: "a", attempts: [] },
    ],
  } as Run;
  assert.deepEqual(say({ run, events: [] }), {
    activity: "Running Run tests.",
    pass: undefined,
    progress: "1 step done",
  });
  const legacy = load("service/tests/fixtures/legacy-runs.json");
  for (const { id, state } of legacy.runs) {
    const events = legacy.events.filter((e: Activity) => e.runId === id);
    assert.match(
      say({ run: state, events }).activity,
      /^[A-Z].*[.?]$/,
      "" + id,
    );
  }
});

test("restricted and redacted facts reach no sentence or count", () => {
  const r = splitVerdict(story);
  // The Step at work is withheld: neither its name nor a total is told.
  const hidden = structuredClone({ run: r.run, events: r.events });
  const pass = hidden.run.steps[0].iterations![1];
  Object.assign(pass.steps[0], { visibility: "restricted" });
  const words = say(hidden);
  assert.doesNotMatch(JSON.stringify(words), /Implement fix\./);
  assert.equal(words.progress, "0 steps done");
  // Watch drops a restricted Step from the Run altogether.
  const dropped = structuredClone({ run: r.run, events: r.events });
  dropped.run.steps.pop();
  assert.equal(say(dropped).progress, "0 steps done");
  // A restricted route or its credentials do not say why a pass came back.
  const route = structuredClone({ run: r.run, events: r.events });
  const back = route.events.find((e) => e.kind === "routed" && e.to === "fix")!;
  back.reason = "Bad token=planted-private";
  assert.match(say(route).pass!, /token=\[Redacted\]/);
  Object.assign(back, { sensitive: true });
  assert.equal(say(route).pass, "Fix · Pass 2 of 5.");
  // A masked Workflow stays masked.
  assert.doesNotMatch(
    JSON.stringify(say(frame("masked"))),
    /FAKE_VALUE|HIDDEN_SUMMARY/,
  );
});

test("a finished Run says how long it took", () => {
  const { run, events } = frame("fallback");
  const start = { ...run, startedAt: 0, finishedAt: 252_000 };
  assert.equal(summarize(start, events).activity, "Finished in 4m 12s.");
});

test("a Run that only moved on keeps the picture it had", () => {
  const { run, events } = reviewRunning(story);
  const { drawing } = summarize(run, events);
  const next = structuredClone({ ...run, status: "paused" as const });
  assert.equal(summarize(next, events, drawing).drawing, drawing);
  // A Run that ended never needs one.
  assert.equal(
    summarize({ ...run, status: "failed" }, events).drawing,
    undefined,
  );
});

test("projects read by their shortest unambiguous name", () => {
  const labels = projectLabels([
    "/home/a/work/relay",
    "/home/a/play/relay",
    "/home/a/film-hub",
    "Local",
  ]);
  assert.deepEqual(
    [...labels.values()],
    ["work/relay", "play/relay", "film-hub", "Local"],
  );
  // One path that ends another keeps enough to differ.
  assert.deepEqual(
    [...projectLabels(["/relay", "/work/relay"]).values()],
    ["/relay", "work/relay"],
  );
});

test("recent times are relative and older ones are left to the date", () => {
  const now = 1_797_500_000_000;
  const min = 60_000;
  assert.equal(ago(now - 20_000, now), "just now");
  assert.equal(ago(now + 5_000, now), "just now");
  assert.equal(ago(now - 90_000, now), "1 min ago");
  assert.equal(ago(now - 59 * min, now), "59 min ago");
  assert.equal(ago(now - 60 * min, now), "1 h ago");
  assert.equal(ago(now - 25 * 60 * min, now), undefined);
});
