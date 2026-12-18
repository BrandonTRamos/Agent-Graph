// Editing rules the canvas relies on. Run with `node --test desktop/test/*.test.ts`.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";
import {
  addToLane,
  changeLane,
  connect,
  findStep,
  laneOf,
  leadsTo,
  removeFromLane,
  removeStep,
} from "../src/editor/definition.ts";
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
});

test("removing a Step never leaves a reference to it", () => {
  // The Review reads the commit Implement fix made.
  assert.equal(
    removeStep(mockup().steps, "implement"),
    "Evaluate reviews reads Implement fix. Change that first.",
  );
  // So does the Workflow result.
  const steps = [data("A", [{ to: "B" }]), data("B", [])];
  assert.equal(
    removeStep(steps, "B", { result: { b: "{{ steps.B.outputs.b }}" } }),
    "The Workflow result reads B. Change that first.",
  );
  // A Prompt file counts too.
  const prompted = [{ ...data("A", [{ to: "B" }]) }, data("B", [])];
  prompted[1].promptFile = "b.md";
  assert.equal(
    removeStep(prompted, "A", { files: { "b.md": "{{ steps.A.outputs.a }}" } }),
    "B reads A. Change that first.",
  );
});

test("removing the first Step puts the Step it led to first", () => {
  const steps = [
    data("A", [{ to: "C" }]),
    data("B", []),
    data("C", [{ to: "B" }]),
  ];
  assert.deepEqual(
    (removeStep(steps, "A") as Step[]).map((s) => s.id),
    ["C", "B"],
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

test("connect adds a default route only where the engine accepts one", () => {
  const steps = [
    data("Choose", [{ to: "Fix", when: ok }]),
    data("Fix", [{ to: "End" }]),
    data("End", []),
  ];
  const linked = connect(steps, "Choose", "End") as Step[];
  assert.deepEqual(linked[0].next, [{ to: "Fix", when: ok }, { to: "End" }]);
  // A second default route would not be last.
  assert.equal(
    connect(steps, "Fix", "Choose"),
    "Fix already has a default route.",
  );
  // A route back to an earlier Step is a cycle.
  assert.equal(
    connect(linked, "End", "Choose"),
    "Choose already leads back to End.",
  );
  assert.equal(connect(steps, "Choose", "Fix"), "Choose already goes to Fix.");
  // The mockup's implement Step already continues to tests.
  const draft = mockup();
  assert.equal(
    connect(draft.steps, "implement", "open"),
    "Implement fix already has a default route.",
  );
});

test("connect never skips a Step that another reads", () => {
  const reads = data("End", []);
  reads.result = { text: "{{ steps.Fix.outputs.text }}" };
  const steps = [
    data("Choose", [{ to: "Fix", when: ok }]),
    data("Fix", [{ to: "End" }]),
    reads,
  ];
  assert.equal(
    connect(steps, "Choose", "End"),
    "Connecting Choose to End would let End run without Fix, which it reads.",
  );
  // The next pass of a Loop reads what the previous pass produced.
  const body = [
    data("Check", [{ to: "Fix", when: ok }]),
    data("Fix", [{ to: "Back" }]),
    data("Back", [{ to: "Again" }]),
  ];
  body[0].prompt = "{{ loop.previous.Fix.outputs.text }}";
  assert.equal(
    connect([{ id: "Again", loop: { steps: body } }], "Check", "Back"),
    "Connecting Check to Back would let the next pass run without Fix, which it reads.",
  );
});

test("connect enters a Loop through its first Step", () => {
  const loop: Step = {
    id: "Again",
    name: "Again",
    loop: { steps: [data("Try", [{ to: "Again", when: ok }])] },
  };
  const steps = [data("Begin", []), loop];
  const linked = connect(steps, "Begin", "Try") as Step[];
  assert.deepEqual(linked[0].next, [{ to: "Again" }]);
  // A body Step reaches only its siblings.
  assert.equal(
    connect(steps, "Try", "Begin"),
    "Connect to another Step at the same level.",
  );
});

test("leadsTo follows routes and fallbacks within a list", () => {
  const steps = [
    data("A", [{ to: "B" }]),
    data("B", []),
    { ...data("C", []), recovery: { timeout: { fallback: "A" } } },
  ];
  assert.equal(leadsTo(steps, "A", "B"), true);
  assert.equal(leadsTo(steps, "B", "A"), false);
  assert.equal(leadsTo(steps, "C", "B"), true);
});

test("a path takes Steps in order and keeps returning its result", () => {
  const example: Definition = JSON.parse(
    readFileSync(join(repo, "examples/parallel.workflow.json"), "utf8"),
  );
  const lane = () => laneOf(findStep(steps, "delivery")!, "item")!;
  let steps = example.steps;
  // In the middle, a Step runs between two others.
  steps = changeLane(steps, "delivery", "item", (l) =>
    addToLane(l, "merge", data("pause")),
  );
  assert.deepEqual(
    lane().map((s) => s.id),
    ["implement", "merge", "pause", "verify"],
  );
  // Added last, it returns what the Step before it returned.
  steps = changeLane(steps, "delivery", "item", (l) =>
    addToLane(l, "verify", data("report")),
  );
  const report = lane().at(-1)!;
  assert.deepEqual(report.outputs, lane().at(-2)!.outputs);
  assert.deepEqual(report.result, {
    verifiedTicket: "{{ path.verify.outputs.verifiedTicket }}",
  });
  // A Step another reads stays; so does the last one if the Step before it
  // returns something else.
  assert.equal(
    removeFromLane(lane(), "implement"),
    "Verify deployment reads Implement ticket.",
  );
  assert.equal(
    removeFromLane(lane(), "verify"),
    "report reads Verify deployment.",
  );
  assert.deepEqual(
    (removeFromLane(lane(), "report") as Step[]).map((s) => s.id),
    ["implement", "merge", "pause", "verify"],
  );
  assert.equal(
    removeFromLane([lane()[0]], "implement"),
    "A path keeps at least one Step.",
  );
  const merge = lane()[1];
  assert.equal(
    removeFromLane(
      [merge, { ...merge, id: "last", name: "Last", outputs: undefined }],
      "last",
    ),
    "Last returns the path's result. Give Merge ticket the same outputs first.",
  );
});

test("removing a terminal limit fallback keeps the Loop and pauses on exhaustion", () => {
  const steps: Step[] = [
    {
      id: "Fix",
      loop: { steps: [data("Build")], onLimit: "fallback", fallback: "Stop" },
    },
    data("Stop"),
  ];
  const original = structuredClone(steps);
  assert.deepEqual(removeStep(steps, "missing"), original);
  assert.deepEqual(removeStep(steps, "Stop"), [
    { id: "Fix", loop: { steps: [data("Build")], onLimit: "pause" } },
  ]);
  assert.deepEqual(steps, original);
});
