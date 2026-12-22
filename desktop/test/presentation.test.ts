// Run with `node --test desktop/test/*.test.ts`. Node 22.18 and later strip
// the types, so the tests need no build step or dependency.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";
import {
  CARD_HEIGHT,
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
  type Edge,
  type Picture,
  type Point,
} from "../src/canvas/presentation.ts";
import { insertAfter } from "../src/editor/definition.ts";
import type { Definition, Step } from "../src/editor/definition.ts";

const repo = join(import.meta.dirname, "../..");
const fixture = "docs/design/workflow-editor.workflow.json";
const workflows = (dir: string) =>
  readdirSync(join(repo, dir))
    .filter((f) => f.endsWith(".workflow.json"))
    .sort()
    .map((f) => dir + "/" + f);
// Files people open. Their text must fit the cards.
const files = [
  fixture,
  ...workflows("examples"),
  ...workflows(".agent-graph/workflows"),
];
// Small Workflows that once drew something wrong.
const fixtures = workflows("desktop/test/fixtures");
const load = (file: string): Definition =>
  JSON.parse(readFileSync(join(repo, file), "utf8"));

function inside(point: Point, box: Box) {
  return (
    point.x > box.x + 1 &&
    point.x < box.x + box.width - 1 &&
    point.y > box.y + 1 &&
    point.y < box.y + box.height - 1
  );
}

// Sample the SVG path an edge draws, independently of the points the
// layout reports.
export function sample(d: string): Point[] {
  const tokens = d.match(/[MLQC]|-?\d*\.?\d+(?:e-?\d+)?/g) ?? [];
  const points: Point[] = [];
  let at: Point = { x: 0, y: 0 };
  let i = 0;
  const num = () => Number(tokens[i++]);
  const pt = () => ({ x: num(), y: num() });
  while (i < tokens.length) {
    const command = tokens[i++];
    if (command === "M") {
      at = pt();
      points.push(at);
      continue;
    }
    const controls =
      command === "L" ? [] : command === "Q" ? [pt()] : [pt(), pt()];
    const end = pt();
    const all = [at, ...controls, end];
    for (let k = 1; k <= 64; k++) {
      const t = k / 64;
      // De Casteljau over the control polygon.
      let row = all;
      while (row.length > 1)
        row = row.slice(1).map((p, j) => ({
          x: row[j].x + (p.x - row[j].x) * t,
          y: row[j].y + (p.y - row[j].y) * t,
        }));
      points.push(row[0]);
    }
    at = end;
  }
  return points;
}

// Every Step, Loop bodies included, by ID.
const flat = (steps: Step[]): Step[] =>
  steps.flatMap((s) => [s, ...flat(s.loop?.steps ?? [])]);
function stepsById(definition: Definition) {
  return new Map(flat(definition.steps).map((s) => [s.id, s]));
}

function readsCleanly(definition: Definition, people: boolean) {
  const picture = present(definition);
  const steps = stepsById(definition);
  const cards = new Map(picture.cards.map((c) => [c.id, c]));

  // Deterministic.
  assert.deepEqual(present(structuredClone(definition)), picture);

  // No overlapping cards.
  for (const [i, a] of picture.cards.entries())
    for (const b of picture.cards.slice(i + 1))
      assert.ok(!overlaps(a, b), `${a.id} overlaps ${b.id}`);

  // No line through a card, a label or a tag. A tag sits on its own rail
  // only.
  const labels = picture.edges.flatMap((e) => (e.label ? [e.label] : []));
  const drawn = new Map(picture.edges.map((e) => [e, sample(e.path)]));
  for (const [edge, points] of drawn) {
    for (const card of picture.cards)
      for (const point of points)
        assert.ok(
          !inside(point, card),
          `${edge.id} passes through ${card.id} at ${point.x},${point.y}`,
        );
    for (const label of labels)
      if (label !== edge.label)
        for (const point of points)
          assert.ok(
            !inside(point, label),
            `${edge.id} runs under label ${label.text}`,
          );
    for (const tag of picture.tags) {
      // The rail: right of every return, where a limit fallback starts.
      const own = (e: Edge) =>
        (e.kind === "return" && e.id.endsWith(">" + tag.loop + ":return")) ||
        (e.kind === "limit" && e.step === tag.loop);
      const returns = picture.edges.filter(
        (e) => own(e) && e.kind === "return",
      );
      const rail = returns.length
        ? Math.max(...returns.flatMap((e) => drawn.get(e)!.map((p) => p.x)))
        : (picture.edges.find(own)?.points[0].x ?? NaN);
      for (const point of points)
        assert.ok(
          !inside(point, tag) || (own(edge) && Math.abs(point.x - rail) < 1),
          `${edge.id} runs under tag ${tag.text} at ${point.x},${point.y}`,
        );
    }
  }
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

  // Labels only on conditional routes that go forward, and every such
  // route is labelled.
  for (const edge of picture.edges) {
    const step = steps.get(edge.step);
    const source = cards.get(edge.from)!;
    const target = cards.get(edge.to)!;
    assert.ok(source && target, edge.id);
    // A route into a Loop draws to the first card of its body.
    const hops = step
      ? routesOf(step).filter(
          (hop) =>
            (edge.kind === "limit") === (hop.fallbackKind === "loop") &&
            (hop.to === target.step ||
              (target.loops.includes(hop.to) &&
                !source.loops.includes(hop.to))),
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

  // One card per reviewer, side by side.
  for (const step of steps.values()) {
    const reviewers = step.review?.reviewers;
    if (!Array.isArray(reviewers)) continue;
    const shown = picture.cards.filter(
      (c) => c.role === "reviewer" && c.step === step.id,
    );
    assert.equal(shown.length, reviewers.length, step.id);
    assert.equal(new Set(shown.map((c) => c.y)).size, 1, step.id);
  }

  // A Parallel's paths are one block: no other card between or beside them.
  for (const step of steps.values()) {
    const paths = picture.cards.filter(
      (c) => c.role === "path" && c.step === step.id,
    );
    if (!paths.length) continue;
    const block = {
      x: Math.min(...paths.map((c) => c.x)),
      y: Math.min(...paths.map((c) => c.y)),
      width: 0,
      height: 0,
    };
    block.width = Math.max(...paths.map((c) => c.x + c.width)) - block.x;
    block.height = Math.max(...paths.map((c) => c.y + c.height)) - block.y;
    for (const card of picture.cards)
      if (!paths.includes(card))
        assert.ok(
          !overlaps(card, block),
          `${card.id} sits among ${step.id}'s paths`,
        );
  }

  // Text that does not fit is marked so the card shows it in full on hover
  // and focus. People's files fit. The check measures the Step's own name,
  // not the title the card shows.
  for (const card of picture.cards) {
    const step = steps.get(card.step);
    const parallel = step?.parallel as
      | {
          collection?: string;
          steps?: Step[];
          branches?: { id: string; steps?: Step[] }[];
        }
      | undefined;
    const column = parallel?.collection
      ? parallel.steps
      : parallel?.branches?.find((b) => b.id === card.branch)?.steps;
    const inner = column?.find((s) => s.id === card.inner);
    const named =
      card.role === "path"
        ? inner
        : card.role === "reviewer" || card.role === "start"
          ? undefined
          : step;
    const name = named ? named.name || named.id : card.title;
    // Side by side, a path's first card names its path.
    const title =
      card.role === "path" &&
      !parallel?.collection &&
      (parallel?.branches?.length ?? 0) > 1 &&
      column?.[0] === inner
        ? card.branch + " · " + name
        : name;
    const space = textSpace(card);
    const fits =
      textWidth(title, TITLE_SIZE, true) <= space &&
      textWidth(card.subtitle, SUBTITLE_SIZE) <= space;
    assert.equal(card.title, title, card.id);
    assert.equal(card.clipped, !fits, `${card.id} "${title}" clipped`);
    if (people)
      assert.ok(
        fits,
        `${card.id} "${title}" / "${card.subtitle}" is truncated`,
      );
  }
  return picture;
}

for (const file of files)
  test(file + " reads cleanly", () => {
    readsCleanly(load(file), true);
  });
for (const file of fixtures)
  test(file + " reads cleanly", () => {
    readsCleanly(load(file), false);
  });

const titles = (picture: Picture, role?: Card["role"]) =>
  picture.cards.filter((c) => !role || c.role === role).map((c) => c.title);
const center = (c: Box) => c.x + c.width / 2;
const right = (c: Box) => c.x + c.width;

test("the fixture draws the mockup", () => {
  const picture = present(load(fixture));
  assert.deepEqual(
    picture.cards.map((c) => [c.title, c.subtitle]),
    [
      ["Issue selected", ""],
      ["Implement fix", "Claude · Sonnet 4.5"],
      ["Run tests", "npm test"],
      ["Codex review", "Codex · Read-only"],
      ["Claude review", "Claude · Read-only"],
      ["Evaluate reviews", "Unanimous · 2 inputs"],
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

test("cards come in reading order: rows from the top, each from the left", () => {
  const ids = (file: string) => present(load(file)).cards.map((c) => c.id);
  assert.deepEqual(ids(fixture), [
    ":start",
    "implement",
    "tests",
    "review:reviewer:0",
    "review:reviewer:1",
    "review",
    "open",
  ]);
  for (const file of [...files, ...fixtures]) {
    const { cards } = present(load(file));
    cards.slice(1).forEach((card, i) => {
      const before = cards[i];
      assert.ok(
        before.y < card.y || (before.y === card.y && before.x < card.x),
        `${file}: ${before.id} reads before ${card.id}`,
      );
    });
  }
});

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
  assert.deepEqual(returns.map((e) => [e.from, e.to]).sort(), [
    ["build", "pr"],
    ["ci", "pr"],
    ["quality", "pr"],
    ["review", "pr"],
    ["test", "pr"],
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

const card = (picture: Picture, title: string) =>
  picture.cards.find((c) => c.title === title)!;
const through = (edge: Edge, box: Box) =>
  sample(edge.path).some((p) => inside(p, box));

test("a return reaches its rail through free space", () => {
  // The mockup with a Wait added after Evaluate reviews, as the editor
  // adds it: the Wait takes over the route back to Fix.
  const definition = load(fixture);
  const wait: Step = {
    id: "wait",
    name: "Wait",
    waitSeconds: 1,
    outputs: { type: "object", properties: {} },
    result: {},
  };
  definition.steps = insertAfter(definition.steps, "review", wait);
  const picture = readsCleanly(definition, true);
  const back = picture.edges.find((e) => e.id === "wait>fix:return")!;
  assert.ok(!through(back, card(picture, "Open pull request")));
  // Between two branches, the one that asks for another pass sits nearer
  // the rail.
  const branch = readsCleanly(
    load("desktop/test/fixtures/return-beside-branch.workflow.json"),
    false,
  );
  assert.ok(card(branch, "Retry").x > card(branch, "Exit").x);
});

test("a Loop's limit fallback leaves its rail", () => {
  for (const file of ["limit-only-way-out", "limit-and-exit"]) {
    const picture = present(
      load(`desktop/test/fixtures/${file}.workflow.json`),
    );
    const limit = picture.edges.filter((e) => e.kind === "limit");
    assert.equal(limit.length, 1, file);
    assert.equal(limit[0].to, "Rescue");
    assert.equal(limit[0].label?.text, "At limit");
    const returns = picture.edges
      .filter((e) => e.kind === "return")
      .flatMap((e) => sample(e.path));
    const rail = Math.max(...returns.map((p) => p.x));
    // It starts on a return line, so the two read as one line that forks,
    // and runs down the rail without turning back.
    const line = sample(limit[0].path);
    assert.ok(
      returns.some((p) => p.x === line[0].x && p.y === line[0].y),
      file,
    );
    const down = line.filter((p) => p.x === rail);
    assert.ok(down.length >= 2, file);
    for (let i = 1; i < line.length; i++)
      assert.ok(line[i].y >= line[i - 1].y, file);
    // Nothing else leads to the fallback.
    assert.deepEqual(
      picture.edges.filter((e) => e.to === "Rescue").map((e) => e.kind),
      ["limit"],
    );
  }
  const exit = present(
    load("desktop/test/fixtures/limit-and-exit.workflow.json"),
  ).edges.find((e) => e.to === "Finish")!;
  assert.equal(exit.from, "Done");
  assert.equal(exit.label, undefined);
});

test("labels tell routes apart truthfully", () => {
  const edges = (file: string) =>
    present(load(`desktop/test/fixtures/${file}.workflow.json`)).edges;
  // A condition and a default to one Step always take that line.
  const same = edges("same-target").filter((e) => e.to === "End");
  assert.equal(same.length, 1);
  assert.equal(same[0].label, undefined);
  assert.equal(same[0].kind, "plain");
  // Two failure categories to one Step name both.
  const rescue = edges("recovery-categories").filter((e) => e.to === "Rescue");
  assert.deepEqual(
    rescue.map((e) => e.label?.text),
    ["On execution or timeout"],
  );
  // A comparison with the empty string still reads.
  assert.equal(
    edges("empty-string").find((e) => e.to === "Left")?.label?.text,
    "Text empty",
  );
});

test("Loops side by side each keep their own rail", () => {
  const picture = present(
    load("desktop/test/fixtures/loops-side-by-side.workflow.json"),
  );
  const rail = (loop: string) =>
    Math.max(
      ...picture.edges
        .filter((e) => e.id.endsWith(">" + loop + ":return"))
        .flatMap((e) => sample(e.path).map((p) => p.x)),
    );
  assert.ok(rail("Foo") < card(picture, "BarStart").x);
  assert.ok(rail("Foo") > right(card(picture, "FooStart")));
});

test("the start pill names its trigger", () => {
  assert.equal(
    present(load("desktop/test/fixtures/ci-in-progress.workflow.json")).cards[0]
      .title,
    "CI in progress",
  );
});

test("a Step name too long for any card is marked for its full text", () => {
  for (const file of ["long-name", "cjk-name"]) {
    const picture = present(
      load(`desktop/test/fixtures/${file}.workflow.json`),
    );
    assert.ok(
      picture.cards.some((c) => c.clipped),
      file,
    );
  }
});
