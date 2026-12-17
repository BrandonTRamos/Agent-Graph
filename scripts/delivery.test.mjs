import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const file = new URL("../.agent-graph/workflows/implement-feature.workflow.json", import.meta.url);
const workflow = JSON.parse(readFileSync(file, "utf8"));
const loop = workflow.steps.find((s) => s.id === "deliver");
const all = [...workflow.steps, ...loop.loop.steps];
const step = (id) => all.find((s) => s.id === id);
// Inline scripts are plain JavaScript, which TypeScript also accepts.
const load = async (id) =>
  (await import(`data:text/javascript,${encodeURIComponent(step(id).script)}`)).default;
const prepare = await load("prepare");
const pr = await load("pr");
const linux = await load("linux");

const base = "a".repeat(40);
const branch = "agent-graph/run-Ab123";
const reviewed = "{{ steps.review.outputs.reviewedHead }}";
const check = {
  name: "Agent Graph Linux",
  status: "COMPLETED",
  conclusion: "SUCCESS",
  detailsUrl: "https://github.com/BrandonTRamos/Agent-Graph/actions/runs/10/job/20",
};

test("the delivery is one file with no sidecars or calls", () => {
  assert.deepEqual(
    workflow.steps.map((s) => s.id),
    ["access", "checkout", "prepare", "deliver", "merge"],
  );
  assert.deepEqual(
    loop.loop.steps.map((s) => s.id),
    ["pr", "implement", "build", "test", "review", "publish", "ci", "linux"],
  );
  for (const s of all) {
    assert.equal(s.scriptFile, undefined, s.id);
    assert.equal(s.promptFile, undefined, s.id);
    assert.ok(s.name.split(" ").length <= 3, s.name);
  }
});

test("only an isolated run supplies the publication branch", () => {
  assert.deepEqual(prepare({ checkout: `${base}\n${branch}\n` }), { base, branch, target: "main" });
  assert.throws(() => prepare({ checkout: `${base}\nmain` }));
  assert.throws(() => prepare({ checkout: `bad\n${branch}` }));
});

test("only a commit the reviewers approved is published", () => {
  assert.deepEqual(step("review").next, [
    {
      to: "deliver",
      when: { ref: "steps.review.outputs.approved", equals: false },
      metadata: { label: "Changes requested" },
    },
    { to: "publish" },
  ]);
  const routes = all.flatMap((s) => [
    ...(s.next ?? []).map((e) => e.to),
    ...Object.values(s.recovery ?? {}).map((r) => r.fallback),
  ]);
  assert.equal(routes.filter((to) => to === "publish").length, 1);
  // The reviewed commit is the tested one: build and test pin it and a clean tree.
  for (const id of ["build", "test"]) {
    const s = step(id);
    assert.equal(s.command.environment.AG_HEAD, "{{ steps.implement.outputs.head }}");
    assert.match(s.command.argv[2], /git rev-parse HEAD\)" = "\$AG_HEAD"/);
    assert.match(s.command.argv[2], /status --porcelain/);
    assert.deepEqual(s.recovery, { testFailure: { fallback: "deliver" } });
  }
  assert.match(step("test").command.argv[2], /delivery\.test\.mjs\n.*rev-parse HEAD/s);
  assert.equal(step("review").review.head, "{{ steps.implement.outputs.head }}");
});

test("the published, inspected and merged commits are the reviewed one", () => {
  const publish = step("publish").github;
  assert.equal(publish.action, "publish");
  assert.equal(publish.head, reviewed);
  assert.equal(publish.reviewedHead, reviewed);
  assert.equal(step("ci").github.head, reviewed);
  assert.equal(step("ci").github.pull, "{{ steps.publish.outputs.pull }}");
  const merge = step("merge").github;
  assert.equal(merge.head, reviewed);
  assert.equal(merge.reviewedHead, reviewed);
  assert.equal(merge.pull, "{{ steps.publish.outputs.pull }}");
});

test("a later pass updates the same PR, even after a pass that stopped locally", () => {
  assert.equal(step("publish").github.pull, "{{ steps.pr.outputs.pull }}");
  assert.equal(step("publish").github.previousHead, "{{ steps.pr.outputs.head }}");
  assert.equal(loop.loop.steps[0].id, "pr");
  const head = "b".repeat(40);
  const first = { published: 0, publishedHead: "", kept: 0, keptHead: "" };
  assert.deepEqual(pr(first), { pull: 0, head: "" });
  const afterPublish = pr({ ...first, published: 7, publishedHead: head });
  assert.deepEqual(afterPublish, { pull: 7, head });
  // The next pass failed its tests and never published.
  const afterLocalFailure = pr({ ...first, kept: afterPublish.pull, keptHead: afterPublish.head });
  assert.deepEqual(afterLocalFailure, { pull: 7, head });
  const later = "c".repeat(40);
  assert.deepEqual(pr({ published: 7, publishedHead: later, kept: 7, keptHead: head }), {
    pull: 7,
    head: later,
  });
});

test("merge requires successful Linux CI on the inspected revision", () => {
  assert.deepEqual(
    step("ci").next.map((e) => [e.to, e.when?.equals]),
    [
      ["deliver", "failed"],
      ["deliver", "changesRequested"],
      ["linux", undefined],
    ],
  );
  assert.equal(step("linux").next, undefined);
  assert.equal(step("linux").typescript.inputs.checks, "{{ steps.ci.outputs.checks }}");
  assert.deepEqual(linux({ checks: [check] }), {});
  for (const checks of [
    [],
    [{ ...check, name: "other" }],
    [{ ...check, conclusion: "SKIPPED" }],
    [{ ...check, status: "IN_PROGRESS" }],
    [{ ...check, detailsUrl: "https://example.org/" }],
  ]) {
    assert.throws(() => linux({ checks }), /Missing successful/);
  }
});

test("the Run pauses after four unsuccessful passes", () => {
  assert.equal(loop.loop.maxIterations, 4);
  assert.equal(loop.loop.onLimit, "pause");
});
