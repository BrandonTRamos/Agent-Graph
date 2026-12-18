// Editing rules the canvas relies on. Run with `node --test desktop/test/*.test.ts`.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";
import { findStep, removeStep } from "../src/editor/definition.ts";
import type { Definition, Route, Step } from "../src/editor/definition.ts";

const repo = join(import.meta.dirname, "../..");
const mockup = (): Definition =>
  JSON.parse(
    readFileSync(
      join(repo, "docs/design/workflow-editor.workflow.json"),
      "utf8",
    ),
  );
const data = (id: string, next?: Route[]): Step => ({
  id,
  name: id,
  result: {},
  outputs: { type: "object", properties: {} },
  ...(next ? { next } : {}),
});
const ok = { ref: "inputs.ok", equals: true };

test("removing a Step keeps every route into it, in order", () => {
  // Choose goes to End when ok, otherwise through Via.
  const steps = [
    data("Choose", [{ to: "End", when: ok }, { to: "Via" }]),
    data("Via", [{ to: "End" }]),
    data("End", []),
  ];
  assert.deepEqual(removeStep(steps, "Via"), [
    data("Choose", [{ to: "End", when: ok }, { to: "End" }]),
    data("End", []),
  ]);
});

test("removing a Step never strands another", () => {
  const steps = [
    data("Choose", [{ to: "Left", when: ok }, { to: "Right" }]),
    data("Left", [{ to: "Join" }]),
    data("Right", [{ to: "Join" }]),
    data("Join", [{ to: "Special", when: ok }, { to: "End" }]),
    data("Special", [{ to: "End" }]),
    data("End", []),
  ];
  assert.equal(
    removeStep(steps, "Join"),
    "Removing Join would leave Special unreachable. Remove or reconnect its route there first.",
  );
  // Its branch gone, the same Step goes.
  const plain = structuredClone(steps);
  plain[3].next = [{ to: "End" }];
  const removed = removeStep(plain, "Join") as Step[];
  assert.deepEqual(removed[1].next, [{ to: "End" }]);
  assert.deepEqual(removed[2].next, [{ to: "End" }]);
  // The Review decides where its body goes: removing it would strand Open
  // pull request.
  assert.match(
    String(removeStep(mockup().steps, "review")),
    /leave Open pull request unreachable/,
  );
});

test("removing the first Step puts the Step it led to first", () => {
  const removed = removeStep(mockup().steps, "implement") as Step[];
  assert.deepEqual(
    removed[0].loop!.steps.map((s) => s.id),
    ["tests", "review", "open"],
  );
});

test("removing a Loop's last Step removes the Loop", () => {
  const steps: Step[] = [
    data("Begin", [{ to: "Fix" }]),
    {
      id: "Fix",
      name: "Fix",
      loop: { steps: [data("Only", [{ to: "Fix", when: ok }])] },
      next: [{ to: "End" }],
    },
    data("End", []),
  ];
  assert.deepEqual(removeStep(steps, "Only"), [
    data("Begin", [{ to: "End" }]),
    data("End", []),
  ]);
  assert.equal(findStep(removeStep(steps, "Only") as Step[], "Fix"), undefined);
});

test("a fallback to a removed Step follows it onward", () => {
  const steps: Step[] = [
    {
      ...data("Run", [{ to: "Check" }]),
      recovery: { timeout: { fallback: "Rescue" } },
    },
    data("Check", []),
    data("Rescue", [{ to: "Report" }]),
    data("Report", []),
  ];
  const removed = removeStep(steps, "Rescue") as Step[];
  assert.deepEqual(removed[0].recovery, { timeout: { fallback: "Report" } });
});
