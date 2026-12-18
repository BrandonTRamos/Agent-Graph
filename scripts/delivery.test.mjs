import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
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

const base = "a".repeat(40);
const branch = "agent-graph/run-Ab12Cd34Ef56Gh78";
const reviewed = "{{ steps.review.outputs.reviewedHead }}";
const none = "0".repeat(40);

// A disposable repository for the real shell guards in Build app and Run tests.
const git = (dir, ...args) =>
  execFileSync("git", ["-c", "user.name=Test", "-c", "user.email=test@example.org", ...args], {
    cwd: dir,
    encoding: "utf8",
  }).trim();
const commit = (dir, name) => {
  writeFileSync(join(dir, name), name);
  git(dir, "add", name);
  git(dir, "commit", "-qm", name);
  return git(dir, "rev-parse", "HEAD");
};
// Run the part of a Step's script that checks the candidate, not the work.
const guard = (id, dir, env) => {
  const script = step(id).command.argv[2];
  const part =
    id === "build"
      ? script.slice(0, script.indexOf("# Install"))
      : script.slice(script.indexOf("# Stop the Run if the tests"));
  return spawnSync("sh", ["-ec", part], {
    cwd: dir,
    env: { ...process.env, ...env },
  }).status;
};

test("the delivery is one file with no sidecars or calls", () => {
  assert.deepEqual(
    workflow.steps.map((s) => s.id),
    ["access", "checkout", "prepare", "deliver", "merge"],
  );
  assert.deepEqual(
    loop.loop.steps.map((s) => s.id),
    ["pr", "implement", "build", "test", "review", "publish", "ci"],
  );
  for (const s of all) {
    assert.equal(s.scriptFile, undefined, s.id);
    assert.equal(s.promptFile, undefined, s.id);
    assert.ok(s.name.split(" ").length <= 3, s.name);
  }
});

// A Step cannot see the Workspace mode. The branch must have the generated
// form; an existing local branch with that exact name would also pass.
test("only a branch of the generated run form is published", () => {
  assert.deepEqual(prepare({ checkout: `${base}\n${branch}\n` }), {
    base,
    branch,
    target: "main",
  });
  assert.throws(() => prepare({ checkout: `${base}\nmain` }));
  assert.throws(() => prepare({ checkout: `${base}\nagent-graph/run-test` }));
  assert.throws(() => prepare({ checkout: `${base}\n${branch}x` }));
  assert.throws(() => prepare({ checkout: `bad\n${branch}` }));
  assert.equal(step("publish").github.branch, "{{ steps.prepare.outputs.branch }}");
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
    assert.equal(step(id).command.environment.AG_HEAD, "{{ steps.implement.outputs.head }}");
  }
  assert.equal(step("review").review.head, "{{ steps.implement.outputs.head }}");
});

test("delivery installs use each sandbox's private npm cache", () => {
  const command = step("build").command;
  assert.deepEqual(command.disposableOutputs, ["desktop/node_modules", "desktop/dist"]);
  const script = command.argv[2];
  assert.ok(script.includes("cp -R /sdk/agent-graph-npm/. /tmp/npm-cache/"));
  assert.ok(script.includes("npm --prefix desktop ci --offline --cache=/tmp/npm-cache"));
  assert.ok(step("implement").prompt.includes("--cache=/tmp/npm-cache"));
  assert.doesNotMatch(script, /target\/npm-cache|\brm\b/);
});

test("a failed build or test takes another pass, and anything else stops the Run", () => {
  for (const [id, label, then] of [
    ["build", "Build failed", "test"],
    ["test", "Tests failed", "review"],
  ]) {
    const s = step(id);
    assert.equal(s.recovery, undefined, id);
    assert.deepEqual(s.next, [
      {
        to: "deliver",
        when: { ref: `steps.${id}.outputs.exitCode`, equals: 1 },
        metadata: { label },
      },
      { to: then },
    ]);
    // The work it protects reports any failure as exit 1.
    assert.match(s.command.argv[2], /\|\| exit 1\n/);
  }
  assert.match(step("build").command.argv[2], /npm --prefix desktop run build \|\| exit 1\n$/);
  assert.match(step("test").command.argv[2], /delivery\.test\.mjs \|\| exit 1\n# Stop/);
  assert.equal(step("build").command.environment.AG_BASE, "{{ steps.prepare.outputs.base }}");
  assert.equal(
    step("build").command.environment.AG_PREVIOUS,
    `{{ loop.previous.implement.outputs.head ?? "${none}" }}`,
  );
});

test("a candidate that is not checked out, is dirty or is not new stops the Run", () => {
  const dir = mkdtempSync(join(tmpdir(), "delivery-"));
  try {
    git(dir, "init", "-q", "-b", "main");
    const start = commit(dir, "base");
    const build = (head, previous) =>
      guard("build", dir, {
        AG_HEAD: head,
        AG_BASE: start,
        AG_PREVIOUS: previous,
      });
    // Pass 1 commits A.
    const a = commit(dir, "a");
    assert.equal(build(a, none), 0);
    // Pass 2 reports a commit that is not checked out.
    assert.equal(build("b".repeat(40), a), 2);
    // Pass 3 reports A again, or reports the base without a commit.
    assert.equal(build(a, a), 2);
    assert.equal(build(a, "b".repeat(40)), 2);
    git(dir, "reset", "-q", "--hard", start);
    assert.equal(build(start, none), 2);
    // A commit beside the last candidate is not new work on top of it.
    const beside = commit(dir, "beside");
    assert.equal(build(beside, a), 2);
    git(dir, "reset", "-q", "--hard", a);
    const c = commit(dir, "c");
    assert.equal(build(c, a), 0);
    writeFileSync(join(dir, "c"), "changed");
    assert.equal(build(c, a), 2);
    git(dir, "checkout", "-q", "--", "c");
    // Tests that move HEAD or leave changes stop the Run too.
    assert.equal(guard("test", dir, { AG_HEAD: c }), 0);
    writeFileSync(join(dir, "left"), "behind");
    assert.equal(guard("test", dir, { AG_HEAD: c }), 2);
    rmSync(join(dir, "left"));
    commit(dir, "moved");
    assert.equal(guard("test", dir, { AG_HEAD: c }), 2);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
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
  const afterLocalFailure = pr({
    ...first,
    kept: afterPublish.pull,
    keptHead: afterPublish.head,
  });
  assert.deepEqual(afterLocalFailure, { pull: 7, head });
  const later = "c".repeat(40);
  assert.deepEqual(pr({ published: 7, publishedHead: later, kept: 7, keptHead: head }), {
    pull: 7,
    head: later,
  });
});

test("merge requires successful Linux CI on the inspected revision", () => {
  const ci = step("ci");
  assert.deepEqual(ci.github.requiredChecks, ["Agent Graph Linux"]);
  assert.deepEqual(
    ci.next.map((e) => [e.to, e.when?.equals]),
    [
      ["deliver", "failed"],
      ["deliver", "changesRequested"],
    ],
  );
  // Only passed ends the pass. Pending, stale or unknown fail the Step.
  assert.deepEqual(ci.outputs.properties.status.enum, ["passed", "failed", "changesRequested"]);
  assert.deepEqual(ci.recovery, { invalidOutput: { maxRetries: 0 } });
  assert.equal(loop.loop.steps.at(-1).id, "ci");
  assert.deepEqual(loop.next, [{ to: "merge" }]);
});

test("the Run pauses after four unsuccessful passes", () => {
  assert.equal(loop.loop.maxIterations, 4);
  assert.equal(loop.loop.onLimit, "pause");
});
