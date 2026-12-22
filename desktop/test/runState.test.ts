// The Run overlay: what each card, line and Loop tag says about a Run. The
// picture must never show something the Run did not do.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";
import { present } from "../src/canvas/presentation.ts";
import {
  measured,
  overlay,
  runDefinition,
  type Passes,
} from "../src/canvas/runState.ts";
import { visibleRun } from "../src/evidence.ts";
import { atEvent } from "../src/replayState.ts";
import type { Activity, Run } from "../src/service";
import { Recorder, reviewRunning, splitVerdict } from "./runs.ts";

const repo = join(import.meta.dirname, "../..");
const load = (path: string) =>
  JSON.parse(readFileSync(join(repo, path), "utf8"));
const story = { definition: load("docs/design/workflow-editor.workflow.json") };

function view(run: Run, events: Activity[], passes: Passes = {}) {
  const { definition, synthetic } = runDefinition(run);
  const picture = present(definition);
  return {
    picture,
    ...overlay(picture, definition, run, events, passes, synthetic),
  };
}

const status = (v: ReturnType<typeof view>, id: string) => v.cards[id]?.status;

test("cards show the state of the latest pass", () => {
  const { run, events } = reviewRunning(story);
  const v = view(run, events);
  assert.equal(status(v, "implement"), "succeeded");
  assert.equal(status(v, "tests"), "succeeded");
  assert.equal(status(v, "review"), "waiting");
  // Not reached yet.
  assert.equal(status(v, "open"), "waiting");
  // A finished card tells its duration when it fits beside the facts.
  assert.match(v.cards.tests.note, /8s$/);
  assert.equal(
    v.cards.implement.note,
    v.picture.cards.find((c) => c.id === "implement")!.subtitle,
  );
  // The line into the running review animates; the finished one does not.
  assert.ok(v.hot.some((id) => id.endsWith(">review:reviewer:0")));
  assert.ok(v.done.includes("implement>tests"));
  assert.ok(!v.hot.includes("implement>tests"));
  assert.equal(v.complete, 2);
});

test("a chosen pass draws only that pass", () => {
  const { run, events } = splitVerdict(story);
  const latest = view(run, events);
  assert.equal(status(latest, "implement"), "running");
  // Pass 2 has not reached the review: no verdict and no count.
  assert.equal(status(latest, "tests"), "waiting");
  assert.equal(status(latest, "review"), "waiting");
  assert.equal(latest.cards["review:reviewer:0"].verdict, undefined);
  assert.equal(latest.cards["review:reviewer:1"].verdict, undefined);
  assert.deepEqual(latest.taken, []);

  const first = view(run, events, { fix: 1 });
  assert.equal(status(first, "implement"), "succeeded");
  assert.equal(status(first, "tests"), "succeeded");
  assert.equal(first.cards.review.verdict, "requestChanges");
  // Out of range picks the nearest pass that exists.
  assert.deepEqual(view(run, events, { fix: 9 }).cards, latest.cards);
});

test("the Loop tag counts passes and highlights the return a pass took", () => {
  const { run, events } = splitVerdict(story);
  const latest = view(run, events);
  assert.equal(latest.loops.fix.text, "Fix · 2/5");
  assert.equal(latest.loops.fix.pass, 2);
  assert.equal(latest.loops.fix.passes, 2);
  assert.equal(latest.loops.fix.looped, false);
  assert.equal(latest.loops.fix.paused, false);

  // An earlier pass shown: the passes run, then which one is shown.
  const first = view(run, events, { fix: 1 });
  assert.equal(first.loops.fix.text, "Fix · 2/5 · Pass 1");
  assert.equal(first.loops.fix.pinned, true);
  assert.equal(first.loops.fix.looped, true);
  assert.deepEqual(first.taken, ["review>fix:return"]);
  const back = first.picture.edges.find((e) => e.id === first.taken[0])!;
  assert.equal(back.kind, "return");
  // The tag's width fits its text.
  assert.ok(first.loops.fix.width > latest.picture.tags[0].width - 20);
  // Fit, reveal and the overflow arrows measure the tag as drawn.
  const tag = first.picture.tags[0];
  const drawn = measured(first.picture, first.loops);
  assert.equal(drawn.tags[0].width, first.loops.fix.width);
  const b = drawn.bounds;
  assert.ok(b.x + b.width >= tag.x + first.loops.fix.width);
  assert.equal(measured(first.picture), first.picture);
});

test("a Loop paused at its limit says so on its tag", () => {
  const { run, events } = splitVerdict(story);
  const paused: Run = {
    ...run,
    status: "paused",
    loopPause: { id: run.id + "-loop-1", stepId: "fix", limit: 5 },
  };
  const v = view(paused, events);
  assert.equal(v.loops.fix.paused, true);
  assert.equal(v.loops.fix.text, "Fix · 2/5 · Paused");
  // A Run paused for something else does not mark the Loop.
  const other = view({ ...run, status: "paused" }, events);
  assert.equal(other.loops.fix.paused, false);
});

test("reviewer cards show each reviewer's state, then its verdict", () => {
  const running = reviewRunning(story);
  const v = view(running.run, running.events);
  assert.equal(status(v, "review:reviewer:0"), "running");
  assert.equal(status(v, "review:reviewer:1"), "running");
  assert.equal(v.cards["review:reviewer:0"].verdict, undefined);
  // The decision waits and counts what it has received.
  assert.equal(status(v, "review"), "waiting");
  assert.match(v.cards.review.note, /0 of 2 reviews$/);

  // Claude reports first: one verdict, one still running.
  const r = reviewRunning(story);
  r.reviewer(["fix", 1, "review"], 1, "reviewerFinished", {
    report: { verdict: "approve", rationale: "Fine", findings: [] },
  });
  const half = view(r.run, r.events);
  assert.equal(half.cards["review:reviewer:1"].verdict, "approve");
  assert.equal(half.cards["review:reviewer:1"].note, "Approved");
  assert.equal(status(half, "review:reviewer:0"), "running");
  assert.match(half.cards.review.note, /1 of 2 reviews$/);
  assert.equal(half.cards.review.verdict, undefined);

  const split = splitVerdict(story);
  const done = view(split.run, split.events, { fix: 1 });
  assert.equal(done.cards["review:reviewer:0"].verdict, "requestChanges");
  assert.equal(done.cards["review:reviewer:0"].note, "Changes requested");
  assert.equal(done.cards["review:reviewer:1"].verdict, "approve");
  assert.equal(done.cards.review.verdict, "requestChanges");
  assert.equal(done.cards.review.note, "Changes requested");
});

test("Replay draws the Run at the chosen event and nothing later", () => {
  const { run, events } = splitVerdict(story);
  const at = (kind: string, index?: number) =>
    events.findIndex(
      (e) =>
        e.kind === kind &&
        (index === undefined ||
          (e as { reviewerIndex?: number }).reviewerIndex === index),
    );
  // Just after Claude's verdict and before Codex's.
  const cut = events.slice(0, at("reviewerFinished", 1) + 1);
  const v = view(atEvent(run, cut), cut);
  assert.equal(v.cards["review:reviewer:1"].verdict, "approve");
  assert.equal(v.cards["review:reviewer:0"].verdict, undefined);
  assert.equal(status(v, "review:reviewer:0"), "running");
  assert.equal(v.cards.review.verdict, undefined);
  assert.match(v.cards.review.note, /1 of 2 reviews$/);
  assert.equal(v.loops.fix.text, "Fix · 1/5");
  assert.equal(v.loops.fix.looped, false);
  assert.deepEqual(v.taken, []);

  // While the tests run: the review has no state of its own yet.
  const early = events.slice(
    0,
    events.findIndex(
      (e) => e.kind === "stepStarted" && e.callPath?.at(-1)?.stepId === "tests",
    ) + 1,
  );
  const e = view(atEvent(run, early), early);
  assert.equal(status(e, "tests"), "running");
  assert.equal(status(e, "review:reviewer:0"), "waiting");
  assert.equal(status(e, "review"), "waiting");
  assert.equal(e.complete, 1);

  // At the end, Replay matches Live.
  const end = view(atEvent(run, events), events, { fix: 1 });
  const live = view(run, events, { fix: 1 });
  assert.deepEqual(end.taken, live.taken);
  for (const id of ["implement", "tests", "review", "review:reviewer:0"])
    assert.equal(end.cards[id].verdict, live.cards[id].verdict, id);
});

test("Parallel paths show their own state and what they wait for", () => {
  const definition = load(
    "desktop/test/fixtures/parallel-beside-step.workflow.json",
  );
  const r = new Recorder(7, "Paths", { definition });
  r.start("Fork");
  r.finish(["Fork"], "succeeded");
  r.start("delivery");
  const fan = r.run.steps.find((s) => s.id === "delivery")!;
  fan.parallel = {
    concurrency: 2,
    branches: [
      {
        id: "path0",
        status: "succeeded",
        current: 1,
        waitingFor: [],
        steps: [
          {
            id: "verify",
            host: "linux-01",
            attempts: [
              {
                number: 1,
                status: "succeeded",
                startedAt: 0,
                finishedAt: 3000,
                output: null,
              },
            ],
          },
        ],
      },
      {
        id: "path1",
        status: "waiting",
        current: 0,
        waitingFor: [{ branchId: "path0", milestone: "readyToMerge" }],
        steps: [],
      },
    ],
  } as never;
  const v = view(r.run, r.events);
  assert.equal(status(v, "delivery:path0:verify"), "succeeded");
  assert.equal(v.cards["delivery:path0:verify"].note, "3s");
  assert.equal(status(v, "delivery:path1:verify"), "waiting");
  assert.equal(
    v.cards["delivery:path1:verify"].note,
    "Waiting for path0 · ready to merge",
  );
  assert.equal(status(v, "delivery"), "running");
  // Not taken: the Run is still going.
  assert.equal(status(v, "Other"), "waiting");
});

test("one card for every item counts the items done", () => {
  const definition = load("examples/parallel.workflow.json");
  const r = new Recorder(8, "Items", { definition });
  r.start("delivery");
  const item = (id: string, status: string, steps: string[]) => ({
    id,
    status,
    current: steps.length,
    waitingFor: [],
    steps: steps.map((s) => ({
      id: s,
      host: "linux-01",
      attempts: [
        {
          number: 1,
          status: "succeeded",
          startedAt: 0,
          finishedAt: 1000,
          output: null,
        },
      ],
    })),
  });
  r.run.steps[0].parallel = {
    concurrency: 2,
    branches: [
      item("a", "succeeded", ["implement", "verify", "merge"]),
      item("b", "running", ["implement"]),
    ],
  } as never;
  const v = view(r.run, r.events);
  assert.equal(v.cards["delivery:item:implement"].note, "2 of 2 done");
  assert.equal(status(v, "delivery:item:implement"), "succeeded");
  assert.equal(v.cards["delivery:item:verify"].note, "1 of 2 done");
  assert.equal(status(v, "delivery:item:verify"), "waiting");
});

test("waiting cards say what they wait for", () => {
  const { run, events } = reviewRunning(story);
  const start = events.slice(0, 1);
  const early = view(atEvent(run, start), start);
  assert.equal(early.cards.tests.note, "Waiting for Implement fix");
  assert.equal(early.cards["review:reviewer:0"].note, "Waiting for Run tests");
  assert.match(early.cards.review.note, /Waiting for Run tests$/);
  assert.equal(early.cards.open.note, "Waiting for Evaluate reviews");
  // Before the Run starts, the first Step of a Loop waits to start.
  assert.match(
    view(atEvent(run, []), []).cards.implement.note,
    /Waiting to start$/,
  );
  // A reviewer still to start, and one that needs both reports first.
  const judged = structuredClone({ run, events });
  const review = judged.run.snapshot!.definition.steps![0].loop!.steps.find(
    (s) => s.review,
  )!.review!;
  const judge = { id: "judge", area: "Verdict", provider: "agy" };
  (review.reviewers as unknown[]).push(judge);
  const at = judged.events.findIndex((e) => e.kind === "reviewStarted");
  const round = judged.events[at].data as unknown as { reviewers: unknown[] };
  round.reviewers = [...round.reviewers, judge];
  const begun = judged.events.slice(0, at + 1);
  const v = view(judged.run, begun);
  assert.equal(v.cards["review:reviewer:0"].note, "Waiting to start");
  assert.equal(v.cards["review:reviewer:2"].note, "Waiting for both reviews");
  // A Step past the one the Run routed to instead has nothing to wait for.
  const bypass = JSON.parse(
    readFileSync(
      join(import.meta.dirname, "fixtures/runs/bypass.json"),
      "utf8",
    ),
  );
  bypass.run.steps.find((s: { id: string }) => s.id === "mid").visibility =
    "restricted";
  bypass.run.steps.find((s: { id: string }) => s.id === "end").attempts = [];
  const { cards } = view(visibleRun(bypass.run), []);
  assert.doesNotMatch(cards.end.note, /Mid/);
  assert.equal(cards.mid, undefined);
});

test("a Run that ended skips the Steps it never reached", () => {
  const { run, events } = reviewRunning(story);
  const pass = run.steps[0].iterations![0];
  pass.status = "failed";
  const v = view({ ...run, status: "failed" }, events);
  assert.equal(status(v, "open"), "skipped");
  // A pass still going does not skip what it may yet reach.
  pass.status = "running";
  assert.equal(status(view(run, events), "open"), "waiting");
});

test("Runs stored before inline Loops still open", () => {
  const fixture = load("service/tests/fixtures/legacy-runs.json");
  const runs = new Map<number, Run>(
    fixture.runs.map((row: { id: number; state: Run }) => [row.id, row.state]),
  );
  const events = (id: number) =>
    fixture.events.filter((e: Activity) => e.runId === id);
  for (const [id, run] of runs) {
    const v = view(run, events(id));
    assert.ok(v.picture.cards.length > 1, "run " + id);
    // No inline Loop: no tag and no pass picker.
    assert.deepEqual(v.loops, {}, "run " + id);
  }
  // An `until` Loop draws as one card with its passes.
  const repeat = view(runs.get(1)!, events(1));
  assert.equal(repeat.cards.repeat.status, "succeeded");
  assert.match(repeat.cards.repeat.note, /^3 passes/);
  // Paused at its limit.
  const limit = view(runs.get(3)!, events(3));
  assert.equal(limit.cards.repeat.status, "paused");
  assert.equal(limit.cards.repeat.note, "Paused at limit");
  // Paused with nothing on record to wait for, as Replay rebuilds it: the
  // card keeps its own state.
  const bare = view({ ...runs.get(3)!, loopPause: undefined }, events(3));
  assert.equal(bare.cards.repeat.status, "running");
  // A called Workflow names its file and is not a Loop.
  const call = view(runs.get(7)!, events(7));
  assert.match(call.cards.call.note, /^Calls write/);
  // A call waiting for approval.
  assert.equal(view(runs.get(4)!, events(4)).cards.call.status, "paused");
});

test("a Watch frame without a snapshot draws its Steps in order", () => {
  const run: Run = {
    id: 9,
    coordinator: "linux-01",
    startedAt: 0,
    finishedAt: null,
    remainingEffects: null,
    status: "running",
    steps: [
      {
        id: "a",
        host: "linux-01",
        attempts: [
          {
            number: 1,
            status: "succeeded",
            startedAt: 0,
            finishedAt: 2000,
            output: null,
          },
        ],
      },
      {
        id: "b",
        host: "linux-01",
        attempts: [
          {
            number: 1,
            status: "running",
            startedAt: 2000,
            finishedAt: null,
            output: null,
          },
        ],
      },
      { id: "c", host: "linux-01", attempts: [] },
    ],
  };
  const v = view(run, []);
  assert.deepEqual(
    v.picture.edges.filter((e) => e.kind === "plain").map((e) => e.id),
    [":start>a", "a>b", "b>c"],
  );
  assert.equal(v.cards.a.note, "2s");
  assert.equal(status(v, "b"), "running");
  assert.equal(status(v, "c"), "waiting");
  // The order is drawn, not recorded: no route claims the Run took it.
  // A Run always starts at its first Step.
  assert.deepEqual(v.hot, []);
  assert.deepEqual(v.done, [":start>a"]);
});

test("the latest pass is shown however many passes ran", () => {
  const r = splitVerdict(story);
  const at = (n: number, id: string) => ["fix", n, id];
  for (const id of ["implement", "tests", "review"]) {
    r.finish(at(2, id), "succeeded");
    r.route(
      at(2, id),
      id === "review" ? "fix" : id === "implement" ? "tests" : "review",
    );
    if (id !== "review")
      r.start(...at(2, id === "implement" ? "tests" : "review"));
  }
  r.endPass("fix", 2, true);
  r.start(...at(3, "implement"));
  const v = view(r.run, r.events);
  assert.equal(v.loops.fix.pass, 3);
  assert.equal(v.loops.fix.text, "Fix · 3/5");
  assert.equal(status(v, "implement"), "running");
  assert.equal(status(v, "tests"), "waiting");
  assert.deepEqual(v.taken, []);
  // Pass 2 routed back; its return lights when it is shown.
  const second = view(r.run, r.events, { fix: 2 });
  assert.equal(status(second, "tests"), "succeeded");
  assert.deepEqual(second.taken, ["review>fix:return"]);
  assert.equal(second.loops.fix.text, "Fix · 3/5 · Pass 2");
});

test("a decision keeps its received count beside the verdict", () => {
  const r = reviewRunning(story);
  const at = ["fix", 1, "review"];
  for (const i of [0, 1])
    r.reviewer(at, i, "reviewerFinished", {
      report: { verdict: "approve", rationale: "Fine", findings: [] },
    });
  r.decide(at, "approve", "Both approve.");
  r.finish(at, "succeeded", { approved: true });
  const v = view(r.run, r.events);
  assert.equal(v.cards.review.verdict, "approve");
  assert.equal(v.cards.review.note, "Approved · 2 of 2");
  // Where both do not fit, the verdict stays.
  const split = splitVerdict(story);
  const s = view(split.run, split.events, { fix: 1 });
  assert.equal(s.cards.review.note, "Changes requested");
});
