import assert from "node:assert/strict";
import test from "node:test";
import prepare from "../.agent-graph/workflows/prepare.ts";
import state from "../.agent-graph/workflows/state.ts";
import publishedPull from "../.agent-graph/workflows/published-pull.ts";

const base = "a".repeat(40);
const branch = "agent-graph/run-Ab123";
const check = {
  name: "Agent Graph Linux",
  status: "COMPLETED",
  conclusion: "SUCCESS",
  detailsUrl: "https://github.com/BrandonTRamos/Agent-Graph/actions/runs/10/job/20",
};
const pass = { pull: 7, status: "passed", checks: [check], head: "b".repeat(40), url: "pr" };

test("only an isolated run supplies the publication branch", () => {
  assert.deepEqual(prepare({ checkout: `${base}\n${branch}\n` }), { base, branch, target: "main" });
  assert.throws(() => prepare({ checkout: `${base}\nmain` }));
  assert.throws(() => prepare({ checkout: `bad\n${branch}` }));
});

test("each published revision uses one route and the same PR", () => {
  assert.deepEqual(publishedPull({ opened: 7, updated: 0 }), { pull: 7 });
  assert.deepEqual(publishedPull({ opened: 0, updated: 7 }), { pull: 7 });
  assert.throws(() => publishedPull({ opened: 7, updated: 7 }));
  assert.throws(() => publishedPull({ opened: 0, updated: 0 }));
  assert.throws(() => state({ ...pass, priorPull: 6 }));
});

test("repairs retain the published revision across a failed local attempt", () => {
  assert.equal(state({ ...pass, status: "failed" }).status, "failed");
  assert.deepEqual(state({ pull: 0, priorPull: 7, priorHead: pass.head, priorUrl: pass.url }),
    { status: "repair", pull: 7, reviewedHead: pass.head, url: pass.url });
});

test("merge requires successful Linux CI on the inspected revision", () => {
  assert.equal(state(pass).reviewedHead, pass.head);
  for (const checks of [[], [{ ...check, name: "other" }], [{ ...check, conclusion: "SKIPPED" }],
    [{ ...check, status: "IN_PROGRESS" }], [{ ...check, detailsUrl: "https://example.org/" }]]) {
    assert.throws(() => state({ ...pass, checks }), /Missing successful/);
  }
});
