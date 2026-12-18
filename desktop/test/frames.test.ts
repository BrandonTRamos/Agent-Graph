// Runs the service really produced, as Watch frames: the Run as it stood
// and the events that led there, trimmed of agent chatter. Each fixture in
// fixtures/runs reproduces a case where the picture once showed something
// the Run did not do.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";
import {
  present,
  SUBTITLE_SIZE,
  textSpace,
  textWidth,
} from "../src/canvas/presentation.ts";
import {
  overlay,
  runDefinition,
  shownPasses,
  type Passes,
} from "../src/canvas/runState.ts";
import { atEvent } from "../src/replayState.ts";
import type { Activity, Run } from "../src/service";

function frame(name: string): { run: Run; events: Activity[] } {
  return JSON.parse(
    readFileSync(join(import.meta.dirname, "fixtures/runs", name + ".json"), {
      encoding: "utf8",
    }),
  );
}

function view(run: Run, events: Activity[], passes: Passes = {}) {
  const { definition, synthetic } = runDefinition(run);
  const picture = present(definition);
  return {
    picture,
    ...overlay(picture, definition, run, events, passes, synthetic),
  };
}

// Replay at the event with this seq.
function replay(name: string, seq?: number, passes: Passes = {}) {
  const { run, events } = frame(name);
  const shown = seq === undefined ? events : events.filter((e) => e.seq <= seq);
  return view(atEvent(run, shown), shown, passes);
}

const lit = (v: { done: string[]; hot: string[] }) => [...v.done, ...v.hot];

test("an untaken conditional route stays dark while its target runs", () => {
  // Start routed to Mid, and Mid to End; Start → End was never taken.
  const { run, events } = frame("bypass");
  for (const v of [view(run, events), replay("bypass")]) {
    assert.equal(v.cards.end.status, "running");
    assert.deepEqual(v.hot, ["mid>end"]);
    assert.ok(!lit(v).includes("start>end"));
    assert.ok(v.done.includes("start>mid"));
  }
});

test("a pass highlights the return it routed along, not a tie", () => {
  // First and Second finished in the same millisecond; the service routed
  // First → Second → Spin.
  const { run, events } = frame("tied");
  for (const v of [view(run, events), replay("tied")]) {
    assert.deepEqual(v.taken, ["second>spin:return"]);
    assert.ok(v.done.includes("first>second"));
    assert.equal(v.loops.spin.looped, true);
  }
});

test("a limit fallback lights the line it took", () => {
  const { run, events } = frame("fallback");
  const limit = view(run, events).picture.edges.find(
    (e) => e.kind === "limit",
  )!;
  for (const v of [view(run, events), replay("fallback")]) {
    assert.ok(v.done.includes(limit.id), limit.id);
    assert.equal(v.cards.after.status, "succeeded");
    assert.equal(v.cards.done.status, "skipped");
    assert.ok(!lit(v).some((id) => id.endsWith(">done")));
  }
});

test("a pass that ended without routing back lights no return", () => {
  const { run, events } = frame("nested");
  // Inner pass 2 of each outer pass exited to Inner done.
  const exited = view(run, events, { outer: 2, inner: 2 });
  assert.equal(exited.loops.inner.looped, false);
  assert.ok(!exited.taken.some((id) => id.endsWith(">inner:return")));
  assert.ok(exited.done.includes("leaf>innerDone"));
  const repeated = view(run, events, { outer: 2, inner: 1 });
  assert.equal(repeated.loops.inner.looped, true);
  assert.ok(repeated.taken.includes("leaf>inner:return"));
  assert.ok(!repeated.done.includes("leaf>innerDone"));
});

test("Replay at an approval inside a pass shows that pass waiting", () => {
  const { run, events } = frame("gate");
  const live = view(run, events);
  const end = replay("gate");
  for (const v of [live, end]) {
    assert.equal(v.loops.repeat.passes, 2);
    assert.equal(v.loops.repeat.text, "Repeat · 2/5");
    assert.equal(v.cards.check.status, "paused");
    assert.match(v.cards.check.note, /Waiting for approval$/);
    assert.equal(v.complete, 0);
  }
  // Pass 1 still reads as done.
  assert.equal(
    replay("gate", 10, { repeat: 1 }).cards.check.status,
    "succeeded",
  );
  // Before the request the second pass does not exist.
  assert.equal(replay("gate", 9).loops.repeat.passes, 1);
});

test("each seek derives Replay's passes from its own event", () => {
  const { run, events } = frame("nested");
  const at = (seq: number) => events.find((e) => e.seq === seq)!;
  // Event 4 sits in outer pass 1, inner pass 1.
  assert.deepEqual(shownPasses({}, at(4)), { outer: 1, inner: 1 });
  // Jumping to the last event shows the latest passes as of that event.
  const passes = shownPasses({}, at(36));
  assert.deepEqual(passes, {});
  const v = view(atEvent(run, events), events, passes);
  assert.equal(v.loops.outer.pass, 2);
  assert.equal(v.loops.inner.pass, 2);
  assert.equal(v.cards.innerDone.status, "succeeded");
  assert.equal(v.cards.outerDone.status, "succeeded");
  assert.equal(v.complete, 5);
  assert.equal(v.total, 5);
  // A pass picked at one event does not follow the reader to another.
  const picked = { seq: 4, passes: { outer: 1 } };
  assert.deepEqual(shownPasses({}, at(4), picked), { outer: 1, inner: 1 });
  assert.deepEqual(shownPasses({}, at(36), picked), {});
  // Leaving Replay restores the Live choice, untouched by Replay.
  assert.deepEqual(shownPasses({ outer: 1 }), { outer: 1 });
  assert.deepEqual(shownPasses({ outer: 1 }, at(36)), {});
});

test("a cancelled pass stops in Replay as it did Live", () => {
  const { run, events } = frame("cancel");
  for (const v of [view(run, events), replay("cancel")]) {
    assert.equal(v.cards.hold.status, "cancelled");
    assert.deepEqual(v.hot, []);
    assert.deepEqual(v.loops.pass.states, ["cancelled"]);
  }
});

test("a failed pass says so", () => {
  const { run, events } = frame("dead");
  for (const v of [view(run, events), replay("dead")]) {
    assert.equal(v.cards.oops.status, "failed");
    assert.match(v.cards.oops.note, /Failed/);
    assert.deepEqual(v.loops.outer.states, ["failed"]);
  }
});

test("Replay rebuilds every path of a collection and what it waits for", () => {
  const { run, events } = frame("collection");
  const live = view(run, events);
  const end = replay("collection");
  for (const id of [
    "delivery:item:implement",
    "delivery:item:merge",
    "delivery:item:verify",
  ]) {
    assert.equal(end.cards[id].note, live.cards[id].note, id);
    assert.equal(end.cards[id].status, live.cards[id].status, id);
  }
  assert.equal(end.cards["delivery:item:implement"].note, "2 of 3 done");
  assert.equal(end.cards["delivery:item:verify"].note, "0 of 3 done");
  // The blocked path is on record from the start.
  const batch = atEvent(run, events).steps[0].parallel!;
  const ui = batch.branches.find((b) => b.id === "ui")!;
  assert.equal(ui.status, "blocked");
  assert.deepEqual(ui.waitingFor, [
    { branchId: "api", milestone: "deploymentVerified" },
  ]);
  assert.equal(batch.partial, undefined);
  // Early on, nothing is done yet out of all three.
  assert.equal(
    replay("collection", 2).cards["delivery:item:implement"].note,
    "0 of 3 done",
  );
});

test("a collection Replay cannot list shows no total", () => {
  const { run, events } = frame("collection");
  const unknown: Run = { ...run, snapshot: { ...run.snapshot!, inputs: {} } };
  const v = view(atEvent(unknown, events), events);
  assert.equal(v.cards["delivery:item:implement"].note, "2 done");
  assert.notEqual(v.cards["delivery:item:implement"].status, "succeeded");
});

test("paths say what they wait for, and their first lines light", () => {
  const { run, events } = frame("parallel");
  for (const v of [view(run, events), replay("parallel")]) {
    assert.equal(
      v.cards["batch:child:produce"].note,
      "Waiting for base · deployment verified",
    );
    assert.equal(v.cards["batch:base:verify"].status, "failed");
    // A failure is said in words, not by color alone.
    assert.match(v.cards["batch:base:verify"].note, /^Failed/);
    assert.ok(v.hot.includes("batch>batch:other:produce"));
    assert.ok(v.hot.includes("batch>batch:queued:produce"));
    assert.ok(!lit(v).includes("batch>batch:child:produce"));
  }
  // Before the queued path starts it waits for a free slot.
  const early = replay("parallel", 3);
  assert.equal(
    early.cards["batch:queued:produce"].note,
    "Waiting for capacity",
  );
  // Each path is named, and every reason fits on its card.
  const v = view(run, events);
  const card = (id: string) => v.picture.cards.find((c) => c.id === id)!;
  assert.deepEqual(
    ["base", "child", "other", "queued"].map(
      (p) => card(`batch:${p}:produce`).title,
    ),
    [
      "base · Produce",
      "child · Produce",
      "other · Produce",
      "queued · Produce",
    ],
  );
  for (const state of [v, early])
    for (const [id, c] of Object.entries(state.cards))
      if (card(id)?.role === "path")
        assert.ok(
          textWidth(c.note, SUBTITLE_SIZE) <= textSpace(card(id)),
          `${id} "${c.note}" is cut`,
        );
});

test("an exhausted retry is not shown as scheduled", () => {
  const { run, events } = frame("terminal");
  for (const v of [view(run, events), replay("terminal")])
    for (const [id, card] of Object.entries(v.cards))
      assert.notEqual(card.note, "Retry scheduled", id);
  // While a retry is scheduled it says so.
  const scheduled = replay("terminal", 41);
  assert.ok(
    Object.values(scheduled.cards).some((c) => c.note === "Retry scheduled"),
  );
});

test("Replay never shows a limit from after the cursor", () => {
  // The inner Loop paused at one pass and was extended to two at event 6.
  const before = replay("extended", 5);
  assert.equal(before.loops.inner.text, "Inner · 1/1 · Paused");
  assert.equal(before.loops.outer.text, "Outer · 1/5");
  const after = replay("extended", 7);
  assert.equal(after.loops.inner.text, "Inner · 2/2");
  assert.equal(after.loops.outer.text, "Outer · 1/5");
  // A top-level Loop extended later keeps its old limit before that.
  const { run, events } = frame("tied");
  const later = structuredClone(run);
  later.steps[0].limit = 3;
  const v = view(atEvent(later, events), events);
  assert.equal(v.loops.spin.text, "Spin · 1/1 · Paused");
  // Before the Loop's first decision, the limit is the definition's.
  const early = events.filter((e) => e.seq <= 2);
  assert.equal(
    view(atEvent(later, early), early).loops.spin.text,
    "Spin · 1/1",
  );
});

test("reviewers named by input draw as cards, and never as braces", () => {
  const { run, events } = frame("dynamic");
  const v = view(run, events);
  const reviewers = v.picture.cards.filter((c) => c.role === "reviewer");
  assert.equal(reviewers.length, 2);
  assert.equal(v.cards["evaluate:reviewer:0"].status, "running");
  const decision = v.picture.cards.find((c) => c.id === "evaluate")!;
  assert.match(decision.subtitle, /^Specialized/);
  // The editor cannot know them: it says where they come from.
  const editor = present(
    run.snapshot!.definition as unknown as Parameters<typeof present>[0],
  );
  for (const card of editor.cards)
    assert.ok(!/\{\{/.test(card.title + card.subtitle), card.subtitle);
  assert.match(
    editor.cards.find((c) => c.id === "evaluate")!.subtitle,
    /Reviewers from input/,
  );
});

test("restricted and credential-shaped values never reach the Run view", () => {
  const { run, events } = frame("masked");
  const v = view(run, events);
  const { definition } = runDefinition(run);
  const shown = [
    ...v.picture.cards.flatMap((c) => [c.title, c.subtitle]),
    ...v.picture.edges.flatMap((e) => (e.label ? [e.label.text] : [])),
    ...v.picture.tags.map((t) => t.text),
    ...Object.values(v.cards).map((c) => c.note),
    ...Object.values(v.loops).map((l) => l.text),
    // The inspector's descriptions read the cleaned definition.
    JSON.stringify(definition),
  ].join("\n");
  assert.ok(!/FAKE_VALUE|HIDDEN_SUMMARY/.test(shown), shown);
  assert.match(shown, /token=\[Redacted\]/);
});

test("the editor masks credential-shaped text on its cards", () => {
  const picture = present({
    version: 1,
    name: "Masked",
    inputs: { type: "object", properties: {} },
    steps: [
      {
        id: "deploy",
        name: "Deploy with token=abc123",
        command: { argv: ["curl", "-H", "Authorization: Bearer abc123def"] },
        next: [{ to: "done", metadata: { label: "password=hunter2" } }],
      },
      { id: "done" },
    ],
  } as never);
  const text = JSON.stringify(picture);
  assert.ok(!/abc123|hunter2/.test(text), text);
});
