import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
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
// Replace the expensive work but execute both sides of the actual shell guards.
const work = {
  quality: "scripts/quality-offline",
  build: "npm --prefix desktop run bundle",
  test: step("test").command.argv[2].match(/# Node tests[^]*?\nNODE\n/)[0],
};
const guard = (id, dir, env, replacement = ":") => {
  const script = step(id).command.argv[2];
  assert.ok(script.includes(work[id]));
  return spawnSync("sh", ["-ec", script.replace(work[id], id === "test" ? replacement + " || code=$?\n" : replacement).replace(/  # Rust units[^]*?  guard\nfi/, "  :\nfi")], {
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
    ["pr", "implement", "quality", "build", "test", "review", "publish", "ci"],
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

test("only quality installs dependencies and type-checks before bundling", () => {
  const command = step("build").command;
  assert.deepEqual(command.disposableOutputs, ["desktop/dist"]);
  assert.match(command.argv[2], /npm --prefix desktop run bundle/);
  assert.doesNotMatch(command.argv[2], / ci |tsc|run build/);
  const offline = readFileSync("scripts/quality-offline", "utf8");
  assert.ok(offline.includes("cp -R /sdk/agent-graph-npm/. /tmp/npm-cache/"));
  assert.match(offline, /npm --prefix desktop ci .*--offline --cache=\/tmp\/npm-cache/);
  assert.ok(step("implement").prompt.includes("--cache=/tmp/npm-cache"));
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
  }
  assert.equal(step("quality").command.environment.AG_BASE, "{{ steps.prepare.outputs.base }}");
  assert.equal(
    step("quality").command.environment.AG_PREVIOUS,
    `{{ loop.previous.implement.outputs.head ?? "${none}" }}`,
  );
});

test("a candidate that is not checked out, is dirty or is not new stops the Run", () => {
  const dir = mkdtempSync(join(tmpdir(), "delivery-"));
  try {
    git(dir, "init", "-q", "-b", "main");
    const start = commit(dir, "base");
    const candidate = (head, previous) =>
      guard("quality", dir, {
        AG_HEAD: head,
        AG_BASE: start,
        AG_PREVIOUS: previous,
      }, "exit 17");
    // Pass 1 commits A.
    const a = commit(dir, "a");
    assert.equal(candidate(a, none), 78);
    // Pass 2 reports a commit that is not checked out.
    assert.equal(candidate("b".repeat(40), a), 2);
    // Pass 3 reports A again, or reports the base without a commit.
    assert.equal(candidate(a, a), 2);
    assert.equal(candidate(a, "b".repeat(40)), 2);
    git(dir, "reset", "-q", "--hard", start);
    assert.equal(candidate(start, none), 2);
    // A commit beside the last candidate is not new work on top of it.
    const beside = commit(dir, "beside");
    assert.equal(candidate(beside, a), 2);
    git(dir, "reset", "-q", "--hard", a);
    const c = commit(dir, "c");
    assert.equal(candidate(c, a), 78);
    writeFileSync(join(dir, "c"), "changed");
    assert.equal(candidate(c, a), 2);
    git(dir, "checkout", "-q", "--", "c");
    for (const id of ["build", "test"]) {
      const run = (work) => guard(id, dir, { AG_HEAD: c }, work);
      assert.equal(run(":"), 0);
      assert.equal(run("false"), 1);
      assert.equal(run("(exit 143)"), 143);
      assert.equal(run("echo dirt > left && false"), 2);
      rmSync(join(dir, "left"));
      assert.equal(run("git reset -q --hard HEAD^"), 2);
      git(dir, "reset", "-q", "--hard", c);
    }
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
  assert.deepEqual(pr(first), { pull: 0, head: "", feedback: "" });
  const afterPublish = pr({ ...first, published: 7, publishedHead: head });
  assert.deepEqual(afterPublish, { pull: 7, head, feedback: "" });
  // The next pass failed its tests and never published.
  const afterLocalFailure = pr({
    ...first,
    kept: afterPublish.pull,
    keptHead: afterPublish.head,
  });
  assert.deepEqual(afterLocalFailure, { pull: 7, head, feedback: "" });
  const later = "c".repeat(40);
  assert.deepEqual(pr({ published: 7, publishedHead: later, kept: 7, keptHead: head }), {
    pull: 7,
    head: later,
    feedback: "",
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

test("offline quality gates the desktop bundle and both independent reviews", () => {
  assert.deepEqual(step("implement").next, [{ to: "quality" }]);
  const quality = step("quality");
  assert.equal(quality.profile, "developer");
  assert.deepEqual(quality.command.disposableOutputs, ["desktop/node_modules", "target/quality"]);
  assert.equal(quality.command.timeoutSeconds, 1200);
  assert.equal(quality.command.environment.CARGO_TARGET_DIR, "/workspace/target/quality");
  assert.equal(quality.command.environment.AG_HEAD, "{{ steps.implement.outputs.head }}");
  assert.match(quality.command.argv[2], /scripts\/quality-offline/);
  assert.equal(step("pr").typescript.inputs.qualityOut, '{{ loop.previous.quality.outputs.stdout ?? "" }}');
  assert.equal(quality.command.environment.AGENT_GRAPH_QUALITY_BATCH, "1");
  assert.deepEqual(quality.next, [
    { to: "deliver", when: { ref: "steps.quality.outputs.exitCode", equals: 42 },
      metadata: { label: "Quality finding" } },
    { to: "build" },
  ]);
  assert.equal(step("implement").agent.model, "gpt-6.3-astra");
  const review = step("review").review;
  assert.equal(review.strategy, "specialized");
  assert.deepEqual(review.reviewers.map(({ id, provider, model }) => [id, provider, model]), [
    ["opus", "claude", "claude-opus-5-5"],
    ["neon", "agy", "gemini-4-neon-high"],
  ]);
});

// Substitute only the external checker, keeping the frozen Workflow guard.
// Each command has private scratch on a Developer Host.
test("only complete evidence for the clean candidate can pass or request repair", () => {
  const dir = mkdtempSync(join(tmpdir(), "candidate-"));
  try {
    git(dir, "init", "-q", "-b", "main");
    const start = commit(dir, "base");
    const head = commit(dir, "change");
    const { finding } = JSON.parse(readFileSync("service/tests/fixtures/delivery-quality.json"));
    const header = `Quality at ${head} (clean)\nPASS TypeScript (44 files)\n`;
    const failed = header + `FAIL ESLint (52 files, 1 finding, exit 1)\n${finding}\n1/5 checks passed\n`;
    const passed = header + "PASS ESLint (52 files)\nPASS Prettier (67 files)\nPASS rustfmt (73 files)\nPASS Clippy (21 targets)\n5/5 checks passed\n";
    function verify(report, code, change = ":") {
      const script = step("quality").command.argv[2].replace("scripts/quality-offline",
        " ( " + change + '; cat "$AG_REPORT"; exit ' + code + " )");
      const evidence = join(dir, ".git", "quality-test.txt");
      writeFileSync(evidence, report + "Rerun scripts/quality\n");
      const path = join(dir, ".git", "report");
      writeFileSync(path, readFileSync(evidence, "utf8") + "Evidence " + evidence + "\n");
      return spawnSync("sh", ["-ec", script], {
        cwd: dir, encoding: "utf8",
        env: { ...process.env, AG_HEAD: head, AG_BASE: start, AG_PREVIOUS: none, AG_REPORT: path },
      });
    }
    assert.equal(verify(failed, 1).status, 42);
    const batch = failed.replace("1 finding,", "8 findings,").replace(finding, Array(6).fill(finding).join("\n"));
    assert.equal(verify(batch, 1).status, 42);
    assert.equal(verify(batch.replace(finding + "\n", ""), 1).status, 78);
    assert.equal(verify(batch.replace(finding, "no remedy"), 1).status, 78);
    assert.equal(verify(passed, 0).status, 0);
    for (const [report, code] of [
      [passed.replace(head, start), 0], [passed.replace("21 targets", "0 targets"), 0],
      [passed.replace("PASS ESLint (52 files)\n", ""), 0], [header, 0], [failed, 0],
      [failed, 143], [passed, 143], [header + "SETUP Cargo\n", 1],
    ]) {
      const result = verify(report, code);
      assert.ok(result.status !== 0 && result.status !== 42, report);
      assert.match(result.stdout + result.stderr, /SETUP/);
    }
    assert.equal(verify(failed, 1, "echo dirty > left").status, 2);
    rmSync(join(dir, "left"));
    assert.equal(verify(passed, 0, "git reset -q --hard HEAD^").status, 2);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("repairs receive only the failed Command and a bounded diagnostic excerpt", () => {
  const success = {
    published: 7, publishedHead: base, kept: 0, keptHead: "",
    qualityCode: 0, qualityOut: "quality passed",
    buildCode: 0, buildOut: "bundle succeeded", buildErr: "nonblocking warning",
    testCode: 0, testOut: "ok\n".repeat(5000),
  };
  assert.equal(pr(success).feedback, "");
  const quality = pr({ ...success, qualityCode: 42, qualityOut: "FAIL ESLint\nfix both files" });
  assert.match(quality.feedback, /FAIL ESLint\nfix both files/);
  assert.doesNotMatch(quality.feedback, /bundle succeeded|nonblocking warning/);
  const build = pr({ ...success, buildCode: 1, buildErr: "broken import" });
  assert.match(build.feedback, /broken import/);
  assert.doesNotMatch(build.feedback, /quality passed/);
  const { feedback } = pr({
    ...success, testCode: 1,
    testOut: success.testOut + "not ok 88 - return rail\nExpected 5\n" + success.testOut,
    testErr: "loader failure\n" + "x".repeat(10000) + "last line",
  });
  assert.match(feedback, /not ok 88 - return rail\nExpected 5/);
  assert.match(feedback, /loader failure/);
  assert.match(feedback, /last line$/);
  assert.doesNotMatch(feedback, /quality passed|bundle succeeded|nonblocking warning/);
  assert.ok(feedback.length <= 4096);
  assert.match(step("implement").prompt, /steps.pr.outputs.feedback/);
  assert.doesNotMatch(step("implement").prompt, /loop.previous.(quality|build|test).outputs/);
  assert.match(step("test").command.argv[2], /desktop\/test\/\*\.test\.ts/);
});

test("Run tests keeps delivery and desktop regressions independent of the offline image", () => {
  const { command, profile } = step("test");
  assert.equal(profile, "developer");
  assert.deepEqual(command.argv.slice(0, 2), ["sh", "-ec"]);
  assert.match(command.argv[2], /node --test scripts\/delivery\.test\.mjs desktop\/test\/\*\.test\.ts/);
  assert.doesNotMatch(JSON.stringify(workflow), /agent-graph-offline-tests|feature-tests\.mjs|AG_TEST_/);
  assert.deepEqual(all.filter(s => s.next?.some(r => r.to === "review")).map(s => s.id), ["test"]);
});

test("Rust units require complete nonempty service and API results before review", (t) => {
  const command = step("test").command;
  assert.deepEqual(command.disposableOutputs, ["target/quality"]);
  assert.equal(command.environment.CARGO_TARGET_DIR, "/workspace/target/quality");
  const script = command.argv[2];
  // Switching native dependency discovery between Clippy and tests
  // invalidates Cargo's aws-lc-sys build and all its dependents.
  const pkgConfig = "export PKG_CONFIG_LIBDIR=/sdk/pkgconfig";
  assert.ok(readFileSync("scripts/quality-offline", "utf8").includes(pkgConfig));
  assert.ok(script.split("cargo test --offline")[0].includes(pkgConfig));
  assert.match(script, /cargo test --offline --locked -p agent-graph-service -p agent-graph-api --lib --bin agent-graph-service --no-fail-fast/);
  const folder = mkdtempSync(join(tmpdir(), "units-"));
  try {
    git(folder, "init", "-q", "-b", "main");
    const head = commit(folder, "base");
    const report = (name, failed = false) =>
      `running 1 test\ntest ${name} ... ${failed ? "FAILED" : "ok"}\n` +
      `test result: ${failed ? "FAILED. 0 passed; 1" : "ok. 1 passed; 0"} failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n`;
    const api = report("api");
    const service = report("service");
    const run = (stdout, exit = 0, mutate = ":") => {
      const simulated = script.replace(work.test, ":\n")
        .replace(/# Rust units[^]*?# Verify Rust results/,
          `printf '%s' "$REPORT" > /tmp/units.out
          ${mutate}
          cargo_code=${exit}
          # Verify Rust results`)
        .replaceAll("/tmp/units.out", ".git/units.out");
      return spawnSync("sh", ["-ec", simulated], {
        cwd: folder, encoding: "utf8",
        env: { ...process.env, REPORT: stdout, AG_HEAD: head },
      });
    };
    assert.equal(run(api + service).status, 0);
    const assertion = "tests::replies_distinguish_empty_results_service_errors_and_invalid_json";
    const captured = "failures:\n\n---- " + assertion + " stdout ----\n" +
      "running 99 tests\ntest fake ... ok\n" + api + "\nfailures:\n    " + assertion + "\n\n";
    const failure = run(report(assertion, true).replace("test result:", captured + "test result:") + service, 101);
    assert.equal(failure.status, 1);
    assert.ok(failure.stderr.includes("FAIL Rust units: " + assertion));
    const { feedback } = pr({
      qualityCode: 0, qualityOut: "5/5 checks passed",
      buildCode: 0, buildOut: "bundle succeeded",
      testCode: failure.status, testOut: "TAP version 13\nok 1 - passed", testErr: "warning before failure\n" + failure.stderr,
    });
    assert.equal(feedback, "test failed (exit 1)\n" + failure.stderr);
    assert.ok(Buffer.byteLength(feedback) <= 4096);
    t.diagnostic(`Rust repair feedback ${Buffer.byteLength(feedback)} bytes`);
    for (const [log, exit] of [
      ["", 0], [api, 0], [api + service, 101], [api + service, 143],
      [report("api", true) + service, 0], ["compile failed", 101],
      [api + service.replace("test service", "test extra ... ok\ntest service"), 0],
      [api + service.replace("0 ignored", "1 ignored"), 0],
      [api + service.replace("1 passed", "0 passed"), 0],
      [api + service.replace("service ... ok", "service ... ignored"), 0],
      [api + "running 0 tests\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n", 0],
    ]) assert.equal(run(log, exit).status, 78, log);
    assert.equal(run(api + service, 0, "echo dirty > extra").status, 2);
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});

test("each fast Node file must finish real tests before Rust runs", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "quick-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  git(dir, "init", "-q", "-b", "main");
  mkdirSync(join(dir, "desktop/test"), { recursive: true });
  mkdirSync(join(dir, "scripts"));
  const pass = 'test("pass", () => console.log("passing-log"));';
  const write = (name, body) =>
    writeFileSync(join(dir, name), 'import test from "node:test";' + body);
  write("scripts/delivery.test.mjs", pass);
  const script = step("test").command.argv[2].split("# Rust units")[0] +
    'echo reached-rust\nfi\nexit "$code"';
  for (const [body, status] of [
    ["", 78], ['test.skip("skip",()=>{})', 78], ['test.todo("later")', 78],
    ['process.exit(0)', 78], ['process.kill(process.pid,"SIGTERM")', 78],
    [pass + pass, 78],
    ['test("bad",()=>{throw Error("failure")})', 1], [pass, 0],
  ]) {
    write("desktop/test/quick.test.ts", body);
    git(dir, "add", ".");
    git(dir, "commit", "-qm", "fixture");
    const env = { ...process.env, AG_HEAD: git(dir, "rev-parse", "HEAD") };
    delete env.NODE_TEST_CONTEXT;
    if (body === pass) {
      // An engine that dies before emitting a verdict cannot request repair.
      const node = join(dir, ".git/node");
      writeFileSync(node, "#!/bin/sh\nexit 1\n");
      chmodSync(node, 0o700);
      const broken = spawnSync("sh", ["-ec", script], {
        cwd: dir, env: { ...env, PATH: join(dir, ".git") + ":" + env.PATH },
      });
      assert.equal(broken.status, 78);
    }
    const result = spawnSync("sh", ["-ec", script], { cwd: dir, env, encoding: "utf8" });
    assert.equal(result.status, status, body + result.stderr);
    assert.equal(result.stdout.includes("reached-rust"), status === 0);
    if (status === 1) {
      const { feedback } = pr({ testCode: 1, testOut: result.stdout, testErr: result.stderr });
      assert.match(feedback, /bad/);
      assert.doesNotMatch(feedback, /passing-log/);
    }
  }
});
