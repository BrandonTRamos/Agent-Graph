// What the dashboard and the Run page say about a Run: recorded Run in,
// words out.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";
import { atEvent } from "../src/replayState.ts";
import { ago, draw, projectLabels, summarize, whatNext } from "../src/words.ts";
import { visibleActivity, visibleRun } from "../src/evidence.ts";
import type { Activity, Run } from "../src/service";
import { Recorder, reviewRunning, splitVerdict } from "./runs.ts";

const repo = join(import.meta.dirname, "../..");
const load = (path: string) =>
  JSON.parse(readFileSync(join(repo, path), "utf8"));
const story = { definition: load("docs/design/workflow-editor.workflow.json") };
const frame = (name: string): { run: Run; events: Activity[] } =>
  load(`desktop/test/fixtures/runs/${name}.json`);

// What Watch and the Run page keep for the reader.
const seen = ({ run, events }: { run: Run; events: Activity[] }) => {
  const visible = visibleRun(run);
  return { run: visible, events: visibleActivity(visible, events) };
};
const say = (recorded: { run: Run; events: Activity[] }) => {
  const { run, events } = seen(recorded);
  const { activity, pass, progress } = summarize(run, events);
  return { activity, pass, progress };
};
// The same Run in Replay, at the event with this seq.
const replay = (recorded: { run: Run; events: Activity[] }, seq = Infinity) => {
  const { run, events } = seen(recorded);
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
  // A decision about a Step the snapshot withholds is withheld with it.
  const withheld = structuredClone(gate);
  Object.assign(withheld.run.snapshot!.definition.steps![0], {
    visibility: "restricted",
  });
  assert.equal(say(withheld).activity, "Paused.");
  assert.doesNotMatch(replay(withheld).activity, /decision|Repeat|Check/);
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
  assert.deepEqual(replay({ ...parallel, run }), some);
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
  // One the Run never reached is withheld by the snapshot alone.
  const unreached = structuredClone({ run: r.run, events: r.events });
  Object.assign(unreached.run.snapshot!.definition.steps![0].loop!.steps[3], {
    visibility: "restricted",
  });
  assert.equal(say(unreached).progress, "0 steps done");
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

// What happens next for one Step, a line for each outcome. A route on record
// reads as one line with its reason.
type Recorded = { run: Run; events: Activity[] };
const next = (
  recorded: Recorded,
  id: string,
  passes: Record<string, number> = {},
) => {
  const { run, events } = seen(recorded);
  const told = whatNext(run, events, draw(run), id, passes);
  if (told?.taken)
    return [told.taken + (told.reason ? ": " + told.reason : "")];
  return told?.outcomes?.map((o) => (o.when ? o.when + " → " : "") + o.then);
};
// The same Step in Replay, at the event with this seq.
const nextAt = (recorded: Recorded, seq: number, id: string) => {
  const { run, events } = seen(recorded);
  const shown = events.filter((e) => e.seq <= seq);
  return next({ run: atEvent(run, shown), events: shown }, id);
};
const recorder = (steps: object[]) =>
  new Recorder(7, "Routes", {
    definition: { name: "Routes", steps: steps as never },
  });

test("a review lists both outcomes and the passes left", () => {
  const r = reviewRunning(story);
  const outcomes = [
    "Both approve → Open pull request",
    "Either asks for changes → Back to Implement fix, 4 passes left",
  ];
  assert.deepEqual(next(r, "review"), outcomes);
  assert.deepEqual(nextAt(r, Infinity, "review"), outcomes);
  assert.deepEqual(next(r, "open"), ["The Run ends"]);
  // The editor's default rule needs both reviewers too.
  const specialized = structuredClone({ run: r.run, events: r.events });
  specialized.run.snapshot!.definition.steps![0].loop!.steps[2].review!.strategy =
    "specialized";
  assert.deepEqual(next(specialized, "review"), outcomes);
  // A third reviewer decides alone.
  const judged = structuredClone({ run: r.run, events: r.events });
  const review = judged.run.snapshot!.definition.steps![0].loop!.steps[2];
  review.review!.strategy = "adjudicated";
  assert.deepEqual(next(judged, "review"), [
    "Approved → Open pull request",
    "Changes requested → Back to Implement fix, 4 passes left",
  ]);
  // A review that leads one way still names both verdicts.
  review.next = [{ to: "open" }];
  assert.deepEqual(next(judged, "review"), [
    "Approved or changes requested → Open pull request",
  ]);
});

test("a finished Step tells the route it took and the recorded reason", () => {
  const r = splitVerdict(story);
  const back = [
    "Went back to Implement fix, 4 passes left: Changes requested. Return to Implement fix for pass 2.",
  ];
  assert.deepEqual(next(r, "review", { fix: 1 }), back);
  assert.deepEqual(next(r, "tests", { fix: 1 }), ["Went to Evaluate reviews"]);
  // The second pass has not come this far.
  assert.deepEqual(next(r, "review"), [
    "Both approve → Open pull request",
    "Either asks for changes → Back to Implement fix, 3 passes left",
  ]);
});

test("Replay tells no route before it was chosen", () => {
  const r = splitVerdict(story);
  const chosen = seqOf(r.events, (e) => e.kind === "routed" && e.to === "fix");
  for (const { seq } of r.events.filter((e) => e.seq < chosen))
    assert.deepEqual(
      nextAt(r, seq, "review"),
      [
        "Both approve → Open pull request",
        "Either asks for changes → Back to Implement fix, 4 passes left",
      ],
      "event " + seq,
    );
  assert.match(nextAt(r, chosen, "review")![0], /^Went back to Implement fix/);
  // A Loop's exit is not told before its own route is on record.
  const nested = frame("nested");
  assert.equal(
    nextAt(nested, 10, "inner")![0],
    "A pass ends without going back → Check",
  );
  assert.deepEqual(nextAt(nested, 12, "inner"), [
    "Went to Check: Pass ended without routing back",
  ]);
});

test("conditions read as words, or as their reference and expected value", () => {
  const steps = [
    {
      id: "check",
      command: { argv: ["true"] },
      next: [
        { to: "a", when: { ref: "steps.check.outputs.exitCode", equals: 0 } },
        { to: "b", when: { ref: "steps.check.outputs.exitCode", equals: 42 } },
        {
          to: "a",
          when: { ref: "inputs.mode", equals: "fast" },
          metadata: { label: "Fast mode" },
        },
        { to: "a", when: { ref: "inputs.mode", equals: "slow" } },
        { to: "b", when: { ref: "inputs.ok", equals: false } },
        { to: "b", when: { ref: "inputs.note", equals: "" } },
        { to: "b", when: { ref: "inputs.ticket", exists: true } },
      ],
      recovery: {
        testFailure: { fallback: "b" },
        network: { maxRetries: 2, fallback: "a" },
      },
    },
    { id: "a", name: "Publish" },
    { id: "b", name: "Repair" },
  ];
  const r = recorder(steps).start("check");
  assert.deepEqual(next(r, "check"), [
    "The command succeeds → Publish",
    "The command exits with 42 → Repair",
    "Fast mode → Publish",
    "inputs.mode is slow → Publish",
    "inputs.ok is false → Repair",
    "inputs.note is empty → Repair",
    "inputs.ticket is present → Repair",
    "Otherwise → The Run ends",
    "The command fails → Repair",
    "It still fails: network → Publish",
  ]);
  r.finish(["check"], "succeeded").route(["check"], "a");
  const route = r.events.at(-1)!;
  delete r.run.steps[0].attempts[0].routing;
  const rule = { ref: "inputs.mode", equals: "slow" };
  route.conditions = [{ rule, value: "slow", matched: true }];
  assert.deepEqual(next(r, "check"), ["Went to Publish: inputs.mode is slow"]);
  route.conditions = [{ rule, value: "fast", matched: false }];
  assert.deepEqual(next(r, "check"), ["Went to Publish: No condition matched"]);
  route.originalTo = "b";
  assert.deepEqual(next(r, "check"), [
    "Went to Publish: Chosen by an Override",
  ]);
  // A recovery route records its category.
  Object.assign(route, { originalTo: undefined, reason: "invalidOutput" });
  assert.deepEqual(next(r, "check"), ["Went to Publish: Invalid output"]);
  // No route is on record when the Workflow ends.
  route.to = null;
  route.reason = undefined;
  assert.deepEqual(next(r, "check"), ["The Run ends: No condition matched"]);
});

test("the last pass tells what the Loop does at its limit", () => {
  const spin = (loop: object, back: object[] = [{ to: "spin" }]) =>
    recorder([
      {
        id: "spin",
        loop: {
          maxIterations: 1,
          steps: [{ id: "tick", next: back }],
          ...loop,
        },
        next: [{ to: "done" }],
      },
      { id: "done" },
      { id: "after" },
    ]).start("spin", 1, "tick");
  assert.deepEqual(next(spin({}), "tick"), [
    "The Run pauses at the limit of 1 pass until you extend it or cancel",
  ]);
  assert.deepEqual(next(spin({ onLimit: "fail" }), "tick"), [
    "The Run fails at the limit of 1 pass",
  ]);
  const fallback = { onLimit: "fallback", fallback: "after" };
  assert.deepEqual(next(spin(fallback), "tick"), [
    "The Run goes to After at the limit of 1 pass",
  ]);
  assert.deepEqual(next(spin(fallback), "spin"), [
    "A pass ends without going back → Done",
    "The last pass asks for another → The Run goes to After at the limit of 1 pass",
  ]);
  // Two passes leave one, and an extension adds to it.
  const more = spin({ maxIterations: 2 });
  assert.deepEqual(next(more, "tick"), ["Back to Tick, 1 pass left"]);
  more.run.steps[0].limit = 4;
  assert.deepEqual(next(more, "tick"), ["Back to Tick, 3 passes left"]);
  // A pass that does not go back leaves the Loop.
  assert.deepEqual(next(spin({}, []), "tick"), ["Spin ends, then Done"]);
  // The service's own records of a pause and a fallback.
  assert.deepEqual(next(frame("pause"), "tick"), [
    "The Run pauses at the limit of 2 passes until you extend it or cancel",
  ]);
  assert.deepEqual(next(frame("fallback"), "tick"), [
    "The Run goes to After at the limit of 2 passes",
  ]);
  assert.deepEqual(next(frame("fallback"), "spin"), [
    "Went to After: Loop limit reached. Taking fallback",
  ]);
});

test("a Parallel Step goes on when every branch finishes", () => {
  const parallel = frame("parallel");
  const outcomes = ["Every branch finishes → Collect"];
  assert.deepEqual(next(parallel, "batch"), outcomes);
  assert.deepEqual(nextAt(parallel, Infinity, "batch"), outcomes);
});

test("a Step withheld inside a Parallel Step leaves no total", () => {
  const { run, events } = frame("parallel");
  assert.match(say({ run, events }).progress, / of \d+ steps done$/);
  const inner = structuredClone(run);
  Object.assign(inner.steps[0].parallel!.branches[0].steps[0], {
    visibility: "restricted",
  });
  const defined = structuredClone(run);
  const [batch] = defined.snapshot!.definition.steps as unknown as {
    parallel: { branches: object[] };
  }[];
  Object.assign(batch.parallel.branches[0], { visibility: "restricted" });
  for (const run of [inner, defined])
    assert.match(say({ run, events }).progress, /^\d+ steps? done$/);
});

test("a Step that ends the Run says so, and nothing follows an ended Run", () => {
  assert.deepEqual(next(frame("nested"), "report"), ["The Run ends"]);
  assert.deepEqual(next(frame("dead"), "oops"), ["The Run stopped here"]);
  assert.equal(next(frame("cancel"), "hold"), undefined);
  // Fallback skipped Done.
  assert.equal(next(frame("fallback"), "done"), undefined);
  // An older Run without a definition knows no routes, only its own words.
  const { run } = recorder([{ id: "a" }, { id: "b" }]).start("a");
  run.snapshot = undefined;
  assert.equal(next({ run, events: [] }, "a"), undefined);
  run.steps[0].attempts[0].routing = "Exit code 1 routes back to Fix";
  assert.deepEqual(next({ run, events: [] }, "a"), [
    "Exit code 1 routes back to Fix",
  ]);
});

test("restricted destinations are not revealed", () => {
  const hide = { visibility: "restricted" as const };
  const clone = (r: Recorded) =>
    structuredClone({ run: r.run, events: r.events });
  const reviewing = clone(reviewRunning(story));
  const body = reviewing.run.snapshot!.definition.steps![0].loop!.steps;
  // The first Step of the body, and the Step after approval.
  Object.assign(body[0], hide);
  Object.assign(body[3], hide);
  const both = [
    "Both approve → A restricted Step",
    "Either asks for changes → Back to a restricted Step, 4 passes left",
  ];
  assert.deepEqual(next(reviewing, "review"), both);
  assert.deepEqual(nextAt(reviewing, Infinity, "review"), both);
  assert.equal(next(reviewing, "open"), undefined);
  // A Step withheld by the Run alone, Live and in Replay.
  const steps = [{ id: "a", next: [{ to: "b" }] }, { id: "b" }];
  const plain = clone(recorder(steps).start("a"));
  Object.assign(plain.run.steps[1], hide);
  assert.deepEqual(next(plain, "a"), ["A restricted Step"]);
  assert.deepEqual(nextAt(plain, Infinity, "a"), ["A restricted Step"]);
  plain.run.steps.pop();
  assert.deepEqual(next(plain, "a"), ["A restricted Step"]);
  // A pass that withholds it.
  const pass = clone(reviewRunning(story));
  Object.assign(pass.run.steps[0].iterations![0].steps[0], hide);
  for (const told of [next(pass, "review"), nextAt(pass, Infinity, "review")])
    assert.match(told![1], /Back to a restricted Step, 4 passes left/);
  // A hidden route is neither named nor taken for the end of the Run.
  const route = clone(recorder(steps).start("a"));
  Object.assign(route.run.snapshot!.definition.steps![0].next![0], hide);
  assert.deepEqual(next(route, "a"), ["Restricted → A restricted Step"]);
  // A route that was taken: its reason may name the Step.
  const taken = recorder(steps).start("a").finish(["a"], "succeeded");
  taken.route(["a"], "b", "Continue to b with token=planted-value");
  const shown = clone(taken);
  assert.doesNotMatch(next(shown, "a")![0], /planted/);
  Object.assign(shown.run.snapshot!.definition.steps![1], hide);
  assert.deepEqual(next(shown, "a"), ["Went to a restricted Step"]);
  Object.assign(shown.events.at(-1)!, hide);
  assert.deepEqual(next(shown, "a"), ["Restricted"]);
  // A condition that reads a restricted Step does not name it.
  const guarded = recorder([
    {
      id: "a",
      next: [{ to: "b", when: { ref: "steps.c.outputs.x", equals: 1 } }],
    },
    { id: "b" },
    { id: "c", ...hide },
  ]).start("a");
  assert.deepEqual(next(guarded, "a"), [
    "Restricted → B",
    "Otherwise → The Run ends",
  ]);
});
