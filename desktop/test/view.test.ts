// Where the canvas opens. Run with `node --test desktop/test/*.test.ts`.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";
import { present } from "../src/canvas/presentation.ts";
import { fitView, initialView } from "../src/canvas/view.ts";
import type { Definition } from "../src/editor/definition.ts";

const fixture = (name: string): Definition =>
  JSON.parse(
    readFileSync(
      join(import.meta.dirname, "fixtures", name + ".workflow.json"),
      "utf8",
    ),
  );

test("a wide graph opens readable with its start in view", () => {
  // Paths fan out to the left of the start, so centering the graph would
  // leave the start pill off screen.
  const definition = fixture("parallel-beside-step");
  const parallel = definition.steps.find((s) => s.parallel)!;
  const paths = (parallel.parallel as { branches: { id: string }[] }).branches;
  for (let i = 0; i < 6; i++)
    paths.push({ ...structuredClone(paths[0]), id: "more" + i });
  const picture = present(definition);
  const start = picture.cards.find((c) => c.role === "start")!;
  for (const width of [420, 600, 900]) {
    const view = initialView(picture, width, 700);
    assert.ok(view.zoom >= 0.75, "never below 75%");
    const left = view.x + start.x * view.zoom;
    const right = view.x + (start.x + start.width) * view.zoom;
    assert.ok(left >= 15 && right <= width - 15, width + ": start in view");
  }
});

test("Fit centers negative bounds and clamps zoom at both extremes", () => {
  const picture = {
    ...present(fixture("parallel-beside-step")),
    bounds: { x: -100, y: -50, width: 200, height: 100 },
  };
  assert.deepEqual(fitView(picture, 230, 224), { zoom: 1, x: 115, y: 112 });
  assert.deepEqual(fitView(picture, 0, 0), { zoom: 0.2, x: 0, y: 0 });
  assert.deepEqual(fitView(picture, 800, 600), { zoom: 1.13, x: 400, y: 300 });
});
