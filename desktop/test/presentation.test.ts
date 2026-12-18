// Run with `node --test desktop/test/*.test.ts`. Node 22.18 and later strip
// the types, so the tests need no build step or dependency.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";
import {
  CARD_HEIGHT,
  everyStep,
  isConditional,
  overlaps,
  present,
  routesOf,
  SUBTITLE_SIZE,
  textSpace,
  textWidth,
  TITLE_SIZE,
  type Box,
  type Card,
  type Picture,
} from "../src/canvas/presentation.ts";
import type { Definition, Step } from "../src/editor/definition.ts";

const repo = join(import.meta.dirname, "../..");
const fixture = "docs/design/workflow-editor.workflow.json";
const files = [
  fixture,
  ...readdirSync(join(repo, "examples"))
    .filter((f) => f.endsWith(".workflow.json"))
    .map((f) => "examples/" + f),
  ...readdirSync(join(repo, ".agent-graph/workflows"))
    .filter((f) => f.endsWith(".workflow.json"))
    .map((f) => ".agent-graph/workflows/" + f),
];
const load = (file: string): Definition =>
  JSON.parse(readFileSync(join(repo, file), "utf8"));

function inside(point: { x: number; y: number }, box: Box) {
  return (
    point.x > box.x + 1 &&
    point.x < box.x + box.width - 1 &&
    point.y > box.y + 1 &&
    point.y < box.y + box.height - 1
  );
}

// Every Step, including the Steps of Parallel paths, by ID.
function stepsById(definition: Definition) {
  return new Map(everyStep(definition.steps).map((s) => [s.id, s]));
}

for (const file of files) {
  test(file + " reads cleanly", () => {
    const definition = load(file);
    const picture = present(definition);
    const steps = stepsById(definition);
    const cards = new Map(picture.cards.map((c) => [c.id, c]));

    // Deterministic.
    assert.deepEqual(present(load(file)), picture);

    // No overlapping cards.
    for (const [i, a] of picture.cards.entries())
      for (const b of picture.cards.slice(i + 1))
        assert.ok(!overlaps(a, b), `${a.id} overlaps ${b.id}`);

    // No edge, label or tag through a card.
    for (const edge of picture.edges)
      for (const card of picture.cards)
        for (const point of edge.points)
          assert.ok(
            !inside(point, card),
            `${edge.id} passes through ${card.id} at ${point.x},${point.y}`,
          );
    const labels = picture.edges.flatMap((e) => (e.label ? [e.label] : []));
    const marks = [...picture.tags, ...labels];
    for (const [i, box] of marks.entries()) {
      for (const card of picture.cards)
        assert.ok(
          !overlaps(box, card),
          `${JSON.stringify(box)} covers ${card.id}`,
        );
      for (const other of marks.slice(i + 1))
        assert.ok(
          !overlaps(box, other),
          `${JSON.stringify(box)} covers ${JSON.stringify(other)}`,
        );
    }
    // Labels never sit on a line. A tag sits only on its own return rail.
    for (const box of marks)
      for (const edge of picture.edges) {
        if (
          "loop" in box &&
          edge.kind === "return" &&
          edge.id.endsWith(">" + box.loop + ":return")
        )
          continue;
        for (const point of edge.points)
          assert.ok(
            !inside(point, box),
            `${edge.id} runs under ${JSON.stringify(box)}`,
          );
      }

    // Labels only on conditional routes that go forward, and every such
    // route is labelled.
    for (const edge of picture.edges) {
      const step = steps.get(edge.step);
      const source = cards.get(edge.from)!;
      const target = cards.get(edge.to)!;
      // A route into a Loop draws to the first card of its body.
      const hops = step
        ? routesOf(step).filter(
            (hop) =>
              hop.to === target.step ||
              (target.loops.includes(hop.to) && !source.loops.includes(hop.to)),
          )
        : [];
      const conditional = hops.length > 0 && hops.every(isConditional);
      if (edge.kind === "return") assert.equal(edge.label, undefined, edge.id);
      else if (edge.label)
        assert.ok(conditional, `${edge.id} labels an unconditional route`);
      else
        assert.ok(
          !conditional,
          `${edge.id} is a conditional route without a label`,
        );
    }

    // One tag per Loop.
    const loops = [...steps.values()].filter((s) => s.loop);
    assert.deepEqual(
      picture.tags.map((t) => t.loop).sort(),
      loops.map((s) => s.id).sort(),
    );

    // One card per reviewer.
    for (const step of steps.values()) {
      const reviewers = step.review?.reviewers;
      if (!Array.isArray(reviewers)) continue;
      const shown = picture.cards.filter(
        (c) => c.role === "reviewer" && c.step === step.id,
      );
      assert.equal(shown.length, reviewers.length, step.id);
      // Side by side.
      assert.equal(new Set(shown.map((c) => c.y)).size, 1, step.id);
    }

    // No truncated title or subtitle.
    for (const card of picture.cards) {
      const space = textSpace(card);
      assert.ok(
        textWidth(card.title, TITLE_SIZE, true) <= space,
        `${card.id} title "${card.title}" is truncated`,
      );
      assert.ok(
        textWidth(card.subtitle, SUBTITLE_SIZE) <= space,
        `${card.id} subtitle "${card.subtitle}" is truncated`,
      );
    }
  });
}

const titles = (picture: Picture, role?: Card["role"]) =>
  picture.cards.filter((c) => !role || c.role === role).map((c) => c.title);
const center = (c: Box) => c.x + c.width / 2;

test("the fixture draws the mockup", () => {
  const picture = present(load(fixture));
  assert.deepEqual(
    picture.cards.map((c) => [c.title, c.subtitle]),
    [
      ["Issue selected", ""],
      ["Implement fix", "Claude · Sonnet 4.5"],
      ["Run tests", "npm test"],
      ["Evaluate reviews", "Unanimous · 2 inputs"],
      ["Codex review", "Codex · Read-only"],
      ["Claude review", "Claude · Read-only"],
      ["Open pull request", "GitHub · main"],
    ],
  );
  const card = (title: string) => picture.cards.find((c) => c.title === title)!;
  // One centered column, reviewers side by side and symmetric.
  for (const title of [
    "Issue selected",
    "Implement fix",
    "Run tests",
    "Evaluate reviews",
    "Open pull request",
  ])
    assert.equal(center(card(title)), 0, title);
  assert.equal(center(card("Codex review")), -center(card("Claude review")));
  assert.ok(center(card("Codex review")) < 0);
  const order = [
    "Issue selected",
    "Implement fix",
    "Run tests",
    "Codex review",
    "Evaluate reviews",
    "Open pull request",
  ];
  for (let i = 1; i < order.length; i++)
    assert.ok(card(order[i - 1]).y < card(order[i]).y, order[i]);
  assert.equal(card("Implement fix").height, CARD_HEIGHT);
  // Purple fork and join, one green labelled route, one return path.
  const kinds = picture.edges.map((e) => [
    cards(picture, e.from),
    cards(picture, e.to),
    e.kind,
    e.label?.text ?? "",
  ]);
  assert.deepEqual(
    kinds.sort(),
    [
      ["Codex review", "Evaluate reviews", "fork", ""],
      ["Claude review", "Evaluate reviews", "fork", ""],
      ["Evaluate reviews", "Implement fix", "return", ""],
      ["Evaluate reviews", "Open pull request", "good", "Approved"],
      ["Implement fix", "Run tests", "plain", ""],
      ["Issue selected", "Implement fix", "plain", ""],
      ["Run tests", "Claude review", "fork", ""],
      ["Run tests", "Codex review", "fork", ""],
    ].sort(),
  );
  assert.deepEqual(
    picture.tags.map((t) => t.text),
    ["Fix · 5×"],
  );
  // The rail runs right of the widest row.
  const rail = Math.max(
    ...picture.edges.find((e) => e.kind === "return")!.points.map((p) => p.x),
  );
  assert.ok(rail > Math.max(...picture.cards.map((c) => c.x + c.width)));
});

function cards(picture: Picture, id: string) {
  return picture.cards.find((c) => c.id === id)!.title;
}

test("the delivery Workflow is one column and one return rail", () => {
  const definition = load(
    ".agent-graph/workflows/implement-feature.workflow.json",
  );
  const picture = present(definition);
  const main = picture.cards.filter((c) => c.role !== "reviewer");
  assert.equal(new Set(main.map(center)).size, 1);
  assert.equal(picture.tags.length, 1);
  const returns = picture.edges.filter((e) => e.kind === "return");
  const rails = new Set(
    returns.map((e) => Math.max(...e.points.map((p) => p.x))),
  );
  assert.equal(rails.size, 1);
  assert.deepEqual(returns.map((e) => e.from).sort(), [
    "build",
    "ci",
    "review",
    "test",
  ]);
  assert.equal(picture.edges.filter((e) => e.label).length, 0);
  assert.equal(titles(picture, "reviewer").length, 2);
});

test("labels name the condition and never join route names", () => {
  const step: Step = {
    id: "check",
    next: [
      { to: "a", when: { ref: "steps.check.outputs.approved", equals: true } },
      {
        to: "b",
        when: { ref: "steps.check.outputs.verdict", equals: "requestChanges" },
      },
      { to: "c" },
    ],
    outputs: { type: "object", properties: {} },
    result: {},
  };
  const leaf = (id: string): Step => ({
    id,
    outputs: { type: "object", properties: {} },
    result: {},
  });
  const picture = present({
    version: 1,
    name: "Labels",
    inputs: { type: "object", properties: {} },
    steps: [step, leaf("a"), leaf("b"), leaf("c")],
  });
  const label = (to: string) => picture.edges.find((e) => e.to === to)?.label;
  assert.equal(label("a")?.text, "Approved");
  assert.equal(label("a")?.tone, "good");
  assert.equal(label("b")?.text, "Request changes");
  assert.equal(label("b")?.tone, "plain");
  assert.equal(label("c"), undefined);
});
