import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";

const script = join(import.meta.dirname, "feature-tests.mjs");
const context = {
  workflow: "a".repeat(64),
  run: 17,
  iteration: 2,
  attempt: 3,
  step: "test",
};
function project(t) {
  const scratch = mkdtempSync(join(tmpdir(), "candidate-"));
  t.after(() => rmSync(scratch, { recursive: true, force: true }));
  const cwd = join(scratch, "repo");
  mkdirSync(join(cwd, "desktop/test"), { recursive: true });
  mkdirSync(join(cwd, "scripts"));
  const git = (...args) =>
    execFileSync(
      "git",
      ["-c", "user.name=Test", "-c", "user.email=test@example.org", ...args],
      { cwd, encoding: "utf8" },
    ).trim();
  git("init", "-q", "--template=");
  const write = (file, data) => writeFileSync(join(cwd, file), data);
  const suite = (code, file = "sample") =>
    write(
      "desktop/test/" + file + ".test.mjs",
      'import test from "node:test"; import assert from "node:assert/strict"; ' +
        code,
    );
  suite('test("sum",()=>assert.equal(2+2,4));');
  const inventory = JSON.stringify({
    desktop: ["desktop/test/sample.test.mjs#sum"],
  });
  write("scripts/test-inventory.json", inventory);
  const commit = () => {
    git("add", ".");
    git("commit", "-qm", "fixture");
    return git("rev-parse", "HEAD");
  };
  const run = (options = {}, args = []) => {
    const env = {
      ...process.env,
      TMPDIR: scratch,
      AG_HEAD: git("rev-parse", "HEAD"),
      AG_TEST_CONTEXT: JSON.stringify(context),
      AG_TEST_GROUPS: "desktop",
      AG_TEST_INVENTORY: createHash("sha256").update(inventory).digest("hex"),
      ...options,
    };
    delete env.NODE_TEST_CONTEXT;
    const result = spawnSync(process.execPath, [script, ...args], {
      cwd,
      env,
      encoding: "utf8",
    });
    assert.equal(result.stderr, "");
    const file = result.stdout.match(/^Evidence (.+)$/m)?.[1];
    assert.ok(file?.startsWith(scratch + "/"), result.stdout);
    assert.equal(statSync(file).mode & 0o777, 0o600);
    const saved = readFileSync(file, "utf8");
    assert.doesNotMatch(result.stdout + saved, /planted-private/);
    return {
      status: result.status,
      output: result.stdout,
      report: JSON.parse(saved),
    };
  };
  return { suite, commit, run, write, cwd };
}

test("a fresh Command includes newly registered tests and binds a clean result to this Attempt", (t) => {
  const { suite, commit, run } = project(t);
  suite('test("new",()=>{});', "extra");
  const head = commit();
  const result = run();
  assert.equal(result.status, 0, result.output);
  assert.match(result.output, /PASS desktop 2\/2/);
  assert.deepEqual(result.report.context, { ...context, head });
  assert.equal(result.report.groups[0].passed.length, 2);
  assert.notEqual(result.report.nonce, run().report.nonce);
});

test("a real failed assertion requests repair with a replay ID and no captured values", (t) => {
  const { suite, commit, run } = project(t);
  suite('test("sum",()=>assert.equal(2+2,5,"planted-private"));');
  commit();
  const { status, output, report } = run();
  assert.equal(status, 42, output);
  assert.match(output, /FAIL desktop 0\/1 .*exit=1.*replay=[a-f0-9]{16}/);
  assert.match(output, /node scripts\/feature-tests.mjs --local desktop/);
  assert.equal(report.groups[0].failed.length, 1);
  suite('test("sum",()=>assert.equal(2+2,4));');
  commit();
  assert.equal(run().status, 0);
});

test("removing a suite or rewriting its reviewed minimum inventory blocks the Command", (t) => {
  const { suite, commit, run, write, cwd } = project(t);
  suite('test("new",()=>{});', "extra");
  commit();
  rmSync(join(cwd, "desktop/test/sample.test.mjs"));
  commit();
  const result = run();
  assert.equal(result.status, 78, result.output);
  assert.match(result.output, /inventory/);
  write(
    "scripts/test-inventory.json",
    '{"desktop":["desktop/test/extra.test.mjs#new"]}',
  );
  commit();
  assert.equal(run().status, 78);
});

test("an unexpected skip is incomplete even when Node exits zero", (t) => {
  const { suite, commit, run } = project(t);
  suite('test.skip("sum",()=>{});');
  commit();
  const result = run();
  assert.equal(result.status, 78, result.output);
  assert.equal(result.report.groups[0].skipped.length, 1);
  assert.match(result.output, /SETUP desktop .*skipped/);
  assert.equal(result.report.groups[0].executed.length, 0);
});

test("a fresh complete report is required for every independently planned shard", async (t) => {
  const { commit, run } = project(t);
  commit();
  const { report } = run();
  const { verify } = await import("./feature-tests/contract.mjs");
  const plan = {
    context: report.context,
    nonce: report.nonce,
    expected: { desktop: report.groups[0].expected },
  };
  const bytes = JSON.stringify(report);
  assert.equal(verify(plan, bytes), 0);
  assert.equal(
    verify(
      { ...plan, expected: { ...plan.expected, service: ["b".repeat(64)] } },
      bytes,
    ),
    78,
  );
  assert.equal(verify({ ...plan, nonce: run().report.nonce }, bytes), 78);
  for (const key of ["workflow", "run", "iteration", "attempt", "step", "head"])
    assert.equal(
      verify({ ...plan, context: { ...plan.context, [key]: "other" } }, bytes),
      78,
    );
  assert.equal(verify(plan, bytes.slice(0, -1)), 78);
  assert.equal(verify(plan, '{"groups":[],' + bytes.slice(1)), 78);
  for (const change of [
    (g) => g.passed.push(...g.passed),
    (g) => g.failed.push(...g.passed),
    (g) => g.executed.pop(),
    (g) => g.expected.pop(),
    (g) => g.ignored.push(...g.passed),
    (g) => (g.signal = "SIGTERM"),
    (g) => (g.durationMs = -1),
    (g) => (g.exit = 1),
  ]) {
    const bad = structuredClone(report);
    change(bad.groups[0]);
    assert.equal(verify(plan, JSON.stringify(bad)), 78);
  }
  report.groups.push(report.groups[0]);
  assert.equal(verify(plan, JSON.stringify(report)), 78);
});

test("a clean checkout must match the reported head both before and after a failing assertion", (t) => {
  const { suite, commit, run, write } = project(t);
  suite(
    'import {writeFileSync} from "node:fs";test("sum",()=>{writeFileSync("changed","planted-private");assert.fail()});',
  );
  commit();
  assert.equal(run({ AG_HEAD: "0".repeat(40) }).status, 78);
  const changed = run();
  assert.equal(changed.status, 78, changed.output);
  assert.match(changed.output, /checkout/);
  assert.equal(changed.report.groups[0].exit, 1);
  write("changed", "dirty");
  assert.equal(run().report.groups.length, 0);
});

test("a zero exit without results or interruption never advances", (t) => {
  const { suite, commit, run } = project(t);
  suite('test("sum",()=>process.exit(0));');
  commit();
  const empty = run();
  assert.equal(empty.status, 78, empty.output);
  assert.doesNotMatch(empty.output, /PASS/);
  suite('test("sum",()=>process.kill(process.pid,"SIGTERM"));');
  commit();
  const stopped = run();
  assert.equal(stopped.status, 78, stopped.output);
  assert.match(stopped.output, /SIGTERM/);
});

test("a focused replay can select a shard but zero matches stop", (t) => {
  const { commit, run } = project(t);
  commit();
  const selected = run({}, ["--local", "desktop", "sample"]);
  assert.equal(selected.status, 0, selected.output);
  assert.match(selected.output, /LOCAL/);
  const empty = run({}, ["--local", "desktop", "absent"]);
  assert.equal(empty.status, 78, empty.output);
  assert.match(empty.output, /zero matches/);
});

test("untrusted context, flags and group names cannot inject output or replace frozen pins", (t) => {
  const { commit, run } = project(t);
  commit();
  for (const options of [
    { AG_TEST_CONTEXT: '{"run":"planted-private"}' },
    { AG_TEST_CONTEXT: "{}" },
    { AG_TEST_GROUPS: "desktop,planted-private" },
    { AG_TEST_GROUPS: "desktop,desktop" },
    { AG_HEAD: "planted-private" },
    { AG_TEST_INVENTORY: "" },
  ])
    assert.equal(run(options).status, 78);
});

test("inventory uses live registration and unittest discovery, including new script suites", (t) => {
  const { suite, write, commit, cwd } = project(t);
  suite('for (const n of [1,2]) test("case "+n,()=>assert.fail());');
  write(
    "scripts/new.test.mjs",
    'import test from "node:test";test("extra",()=>{});',
  );
  write(
    "scripts/test_new.py",
    "import unittest\nclass Checks(unittest.TestCase):\n def test_more(self): self.fail()\n",
  );
  mkdirSync(join(cwd, "service/tests"), { recursive: true });
  write(
    "service/tests/workspace_artifacts.py",
    "import unittest\nclass Cleanup(unittest.TestCase):\n def test_files(self): self.fail()\n",
  );
  commit();
  const output = execFileSync(
    process.execPath,
    [script, "--list", "desktop,delivery,python"],
    { cwd, encoding: "utf8", env: { ...process.env, TMPDIR: join(cwd, "..") } },
  );
  const inventory = JSON.parse(readFileSync(output.trim(), "utf8"));
  assert.deepEqual(inventory, {
    desktop: [
      "desktop/test/sample.test.mjs#case 1",
      "desktop/test/sample.test.mjs#case 2",
    ],
    delivery: ["scripts/new.test.mjs#extra"],
    python: [
      "test_new.Checks.test_more",
      "workspace_artifacts.Cleanup.test_files",
    ],
  });
});

test("Cargo discovers test binaries and doctests and refuses an unassigned ignore", (t) => {
  const { write, commit, cwd } = project(t);
  mkdirSync(join(cwd, "service/src"), { recursive: true });
  write("Cargo.toml", '[workspace]\nmembers=["service"]\nresolver="2"\n');
  write(
    "service/Cargo.toml",
    '[package]\nname="fixture"\nversion="0.1.0"\nedition="2024"\n',
  );
  write(
    "service/src/lib.rs",
    "/// ```\n/// assert!(true);\n/// ```\npub fn x(){}\n#[test] fn first(){}",
  );
  execFileSync("cargo", ["generate-lockfile", "--offline"], { cwd });
  commit();
  const list = () =>
    spawnSync(process.execPath, [script, "--list", "service"], {
      cwd,
      encoding: "utf8",
      env: {
        ...process.env,
        TMPDIR: join(cwd, ".."),
        CARGO_TARGET_DIR: join(cwd, "../target"),
      },
    });
  const current = list();
  assert.equal(current.status, 0, current.stdout);
  const inventory = JSON.parse(readFileSync(current.stdout.trim(), "utf8"));
  assert.equal(inventory.service.length, 2);
  assert.ok(inventory.service.some((id) => id.endsWith("#first")));
  write("service/src/lib.rs", "#[test] #[ignore] fn first(){}");
  commit();
  const ignored = list();
  assert.equal(ignored.status, 78, ignored.stdout);
  assert.match(ignored.stdout, /unexpected ignore.*replay=[0-9a-f]{16}/);
});

test("installed-client shards require their own completion marker", (t) => {
  const { write, commit, run } = project(t);
  const steps = [
    "production",
    "ready",
    "keyboard",
    "save",
    "reopen",
    "reconnect",
    "gate",
    "conflict",
    "connect",
    "correction",
    "mcp",
    "disconnected",
    "watch",
    "replay",
    "layout",
    "notifications",
    "review",
  ];
  const inventory = JSON.stringify({
    installed: ["scripts/smoke.sh#" + steps.join("+")],
  });
  write("scripts/test-inventory.json", inventory);
  const env = {
    AG_TEST_INVENTORY: createHash("sha256").update(inventory).digest("hex"),
    AG_TEST_GROUPS: "installed",
  };
  write("scripts/smoke.sh", "echo planted-private\n");
  commit();
  assert.equal(run(env).status, 78);
  write("scripts/smoke.sh", "echo 'Installed desktop smoke passed'\n");
  commit();
  assert.equal(run(env).status, 78);
  const smoke = (names, end = "Installed desktop smoke passed", exit = 0) => {
    write(
      "scripts/smoke.sh",
      [
        ...names.map((name) => "echo 'Journey " + name + "'"),
        "echo '" + end + "'",
        "exit " + exit,
        "",
      ].join("\n"),
    );
    commit();
    return run(env);
  };
  assert.equal(smoke(steps.slice(1)).status, 78);
  assert.equal(smoke([...steps, "review"]).status, 78);
  assert.equal(smoke([], "Journey assertion failed", 1).status, 78);
  const stopped = smoke(steps.slice(0, 3), "planted-private", 1);
  assert.equal(stopped.status, 78);
  assert.equal(stopped.report.groups[0].reason, "incomplete interaction=save");
  const beforeMcp = steps.slice(0, steps.indexOf("mcp"));
  const interrupted = smoke(beforeMcp, "Incomplete mcp_smoke.py:86", 1);
  assert.equal(interrupted.status, 78);
  assert.equal(interrupted.report.groups[0].reason, "incomplete interaction=mcp location=mcp_smoke.py:86");
  const unsafe = smoke(beforeMcp, "Incomplete planted-private:12", 1);
  assert.equal(unsafe.status, 78);
  assert.equal(unsafe.report.groups[0].reason, "incomplete interaction=mcp");
  const fault = smoke(steps.slice(0, 2), "Journey assertion failed", 1);
  assert.equal(fault.status, 42);
  assert.equal(fault.report.groups[0].interaction, "keyboard");
  assert.match(fault.output, /REPAIR installed interaction=keyboard replay=/);
  assert.equal(smoke(steps).status, 0);
});

test("a failed shard stays failed even when the next shard passes", (t) => {
  const { suite, commit, run } = project(t);
  suite('test("one",()=>assert.fail("planted-private"));', "a");
  commit();
  const result = run();
  assert.equal(result.status, 42, result.output);
  assert.equal(result.report.groups[0].exit, 1);
  assert.equal(result.report.groups[0].passed.length, 1);
});

test("an overlong discovery stream is bounded and never promoted to evidence", (t) => {
  const { suite, commit, run } = project(t);
  suite('console.log("planted-private".repeat(400000)); test("sum",()=>{});');
  commit();
  const result = run();
  assert.equal(result.status, 78, result.output);
  assert.match(result.output, /output limit/);
  assert.ok(result.output.length < 1000);
});

test("Full verification alone pins every reviewed group and inventory digest", async () => {
  const workflow = JSON.parse(
    readFileSync(
      ".agent-graph/workflows/full-verification.workflow.json",
      "utf8",
    ),
  );
  const { groups } = await import("./feature-tests/suites.mjs");
  assert.equal(workflow.name, "Full verification");
  assert.deepEqual(workflow.inputs.properties, {});
  assert.deepEqual(workflow.triggers ?? [], []);
  assert.deepEqual(
    workflow.steps.map((s) => [s.id, s.profile]),
    [
      ["checkout", "readOnly"],
      ["test", "developer"],
    ],
  );
  const { command, approval, next } = workflow.steps[1];
  assert.ok(approval);
  assert.equal(next, undefined);
  assert.deepEqual(command.argv, ["agent-graph-offline-tests"]);
  assert.equal(command.cwd, ".");
  assert.equal(command.disposableOutputs, undefined);
  assert.equal(command.resolveEnvironment, true);
  assert.equal(
    command.environment.AG_HEAD,
    "{{ steps.checkout.outputs.stdout }}",
  );
  assert.deepEqual(
    command.environment.AG_TEST_GROUPS.split(","),
    Object.keys(groups),
  );
  assert.ok(
    command.timeoutSeconds >=
      Object.values(groups).reduce((a, b) => a + b) + 1200,
  );
  const inventory = readFileSync("scripts/test-inventory.json");
  assert.equal(command.environment.AG_TEST_CONTEXT, "service-v1");
  assert.equal(
    command.environment.AG_TEST_INVENTORY,
    createHash("sha256").update(inventory).digest("hex"),
  );
  assert.deepEqual(
    command.environment.AG_TEST_GROUPS.split(","),
    Object.keys(JSON.parse(inventory)),
  );
});

test("a missing required group, a malformed file or an unverified exit cannot certify a run", async (t) => {
  const { commit, run } = project(t);
  commit();
  const visual = run({}, ["--local", "visual"]);
  assert.equal(visual.status, 78);
  assert.match(visual.output, /visual setup=missing/);
  const missing = run({ AG_TEST_GROUPS: "desktop,python" });
  assert.equal(missing.status, 78, missing.output);
  assert.match(missing.output, /SETUP.*inventory/);
  const { report } = run();
  const { verify } = await import("./feature-tests/contract.mjs");
  const plan = {
    nonce: report.nonce,
    context: report.context,
    expected: { desktop: report.groups[0].expected },
  };
  for (const change of [
    (r) => (r.reason = "checkout"),
    (r) => (r.groups[0].status = "SETUP"),
    (r) => (r.groups[0].durationMs = 99999999),
    (r) => (r.groups[0].failed = ""),
    (r) => (r.groups[0].reason = "tool unavailable"),
  ]) {
    const bad = structuredClone(report);
    change(bad);
    assert.equal(verify(plan, JSON.stringify(bad)), 78);
  }
});

test("a failure identifies its shard without forwarding successful logs", (t) => {
  const { write, commit, run } = project(t);
  write(
    "scripts/bad.test.mjs",
    'import test from "node:test"; import assert from "node:assert/strict";test("bad",()=>assert.fail("planted-private"));',
  );
  const inventory = JSON.stringify({
    desktop: ["desktop/test/sample.test.mjs#sum"],
    delivery: ["scripts/bad.test.mjs#bad"],
  });
  write("scripts/test-inventory.json", inventory);
  commit();
  const hash = createHash("sha256").update(inventory).digest("hex");
  assert.equal(
    run({ AG_TEST_INVENTORY: hash, AG_TEST_GROUPS: "desktop" }).status,
    78,
  );
  const result = run({
    AG_TEST_INVENTORY: hash,
    AG_TEST_GROUPS: "desktop,delivery",
  });
  assert.equal(result.status, 42, result.output);
  assert.match(
    result.output,
    /^REPAIR delivery replay=[0-9a-f]{16} node scripts\/feature-tests.mjs --local delivery [0-9a-f]{16}$/m,
  );
  assert.match(result.output, /^Verified [0-9a-f]{64}$/m);
});

test("decision probes reject missing or skipped cases and detect surviving faults", (t) => {
  const { commit, run, write, cwd } = project(t);
  write(
    "scripts/test-inventory.json",
    JSON.stringify({ decisions: ["fault/layout"] }),
  );
  mkdirSync(join(cwd, "desktop/src/canvas"), { recursive: true });
  write("desktop/src/canvas/view.ts", "export const MIN_ZOOM = 0.2;");
  write(".gitignore", "desktop/node_modules/\n");
  mkdirSync(join(cwd, "desktop/node_modules"));
  write("desktop/node_modules/sentinel", "original");
  const name = "Fit centers negative bounds and clamps zoom at both extremes";
  const probe = (code) => {
    write(
      "desktop/test/view.test.ts",
      'import test from "node:test"; import assert from "node:assert/strict"; import { MIN_ZOOM } from "../src/canvas/view.ts"; ' +
        code,
    );
    commit();
    return run({}, ["--local", "decisions", "fault/layout"]);
  };
  assert.equal(probe('test("unrelated",()=>{})').status, 78);
  assert.equal(probe(`test.skip("${name}",()=>{})`).status, 78);
  assert.equal(probe(`test("${name}",()=>assert.ok(MIN_ZOOM > 0))`).status, 42);
  assert.equal(
    probe(`import {writeFileSync} from "node:fs";
      test("${name}",()=>{
        writeFileSync("desktop/node_modules/sentinel","changed");
        assert.equal(MIN_ZOOM,0.2);
      })`).status,
    0,
  );
  assert.equal(readFileSync(join(cwd, "desktop/node_modules/sentinel"), "utf8"), "original");
});

test("desktop coverage counts both outcomes and keeps unloaded TSX in scope", async () => {
  const { instrument } = await import("./feature-tests/coverage.mjs");
  const sites = new Map();
  const code = instrument(
    "a.ts",
    "const answer = (ok: boolean) => ok && ok ? 42 : 0;\nanswer(true);",
    sites,
  );
  instrument("b.tsx", "export const App = () => <p/>;", sites);
  const hits = new Set();
  const { stripTypeScriptTypes } = await import("node:module");
  Function(
    "globalThis",
    stripTypeScriptTypes(code),
  )({
    __agHit(id, value) {
      hits.add(arguments.length === 1 ? id : id + Number(!!value));
      return value;
    },
  });
  assert.deepEqual([...sites.keys()], ["a.ts", "b.tsx"]);
  assert.equal(
    sites.get("a.ts").branches.filter((id) => hits.has(id)).length,
    2,
  );
  assert.equal(sites.get("a.ts").branches.length, 4);
  assert.equal(sites.get("b.tsx").lines.size, 1);
  assert.ok(
    [...sites.get("b.tsx").lines.values()].every((id) => !hits.has(id)),
  );
});

test("Rust totals exclude test-only lines and retain unexecuted production lines", async () => {
  const { productionLines } = await import("./feature-tests/coverage.mjs");
  const bin = "SF:/copy/src.rs\nDA:2,0\nDA:4,0\nend_of_record\n";
  const tests = "SF:/copy/src.rs\nDA:2,5\nDA:9,1\nend_of_record\n";
  assert.deepEqual(productionLines("/copy", ["src.rs"], bin, tests), {
    "src.rs": [1, 2],
  });
  assert.throws(() => productionLines("/copy", ["unloaded.rs"], bin, tests));
});

test("a loss on one module cannot be offset by a gain on another", async () => {
  const { meetsBaseline } = await import("./feature-tests/decisions.mjs");
  const before = { a: [1, 2, 2, 2], b: [1, 2, 0, 2] };
  assert.ok(meetsBaseline(before, before));
  assert.equal(
    meetsBaseline(before, { a: [1, 2, 1, 2], b: [2, 2, 2, 2] }),
    false,
  );
  assert.equal(
    meetsBaseline(before, { a: [0, 2, 2, 2], b: [2, 2, 2, 2] }),
    false,
  );
  assert.throws(() => meetsBaseline(before, { b: [2, 2, 2, 2] }));
  assert.throws(() => meetsBaseline(before, {}));
});

test("the saved decision report must include measurements supporting its verdict", async (t) => {
  const { commit, run } = project(t);
  commit();
  const { report } = run();
  const { verify } = await import("./feature-tests/contract.mjs");
  const id = createHash("sha256").update("coverage/desktop").digest("hex");
  const group = report.groups[0];
  group.name = "decisions";
  group.expected = group.executed = group.passed = [id];
  const plan = {
    context: report.context,
    nonce: report.nonce,
    expected: { decisions: [id] },
  };
  const status = () => verify(plan, JSON.stringify(report));
  assert.equal(status(), 78);
  group.coverage = JSON.parse(
    readFileSync("scripts/feature-tests/coverage.json"),
  ).desktop;
  assert.equal(status(), 0);
  group.coverage["desktop/src/evidence.ts"][2] = 0;
  assert.equal(status(), 78);
  group.status = "FAIL";
  group.passed = [];
  group.failed = [id];
  group.exit = 1;
  assert.equal(status(), 42);
});

test("test names, nested failure values and both log streams stay out of evidence and repair", (t) => {
  const { suite, commit, run } = project(t);
  suite(`
    test("sum", () => console.log("planted-private-success"));
    test("planted-private-name", () => {
      console.error("planted-private-stderr");
      assert.deepEqual([{password: "planted-private-value"}], []);
    });
  `);
  commit();
  const result = run();
  const digest = createHash("sha256")
    .update("desktop/test/sample.test.mjs#planted-private-name")
    .digest("hex");
  const id = digest.slice(0, 16);
  assert.equal(result.status, 42);
  assert.deepEqual(result.report.groups[0].failed, [digest]);
  assert.deepEqual(
    result.output.split("\n").filter((s) => s.startsWith("REPAIR")),
    [
      `REPAIR desktop replay=${id} node scripts/feature-tests.mjs --local desktop ${id}`,
    ],
  );
  assert.match(result.output, /FAIL desktop 1\/2/);
  suite('test("sum",()=>{}); test("planted-private-name",()=>{});');
  commit();
  const corrected = run();
  assert.equal(corrected.status, 0);
  assert.doesNotMatch(corrected.output, /REPAIR/);
  assert.match(corrected.output, /PASS desktop 2\/2/);
});

test("a benchmark pass line without measurements stops the Command", (t) => {
  const { write, commit, run } = project(t);
  const inventory = JSON.stringify({
    benchmark: ["scripts/smoke.sh --benchmark#startup+idle+pan+zoom+input+redraw+cycles+replay"],
  });
  write("scripts/test-inventory.json", inventory);
  write("scripts/benchmark.py", "");
  write("scripts/smoke.sh", "echo 'Installed benchmark passed'\n");
  commit();
  assert.equal(
    run({
      AG_TEST_INVENTORY: createHash("sha256").update(inventory).digest("hex"),
      AG_TEST_GROUPS: "benchmark",
    }).status,
    78,
  );
});

test("benchmark setup identifies contention without exposing raw output", (t) => {
  const { write, commit, run } = project(t);
  const inventory = JSON.stringify({
    benchmark: ["scripts/smoke.sh --benchmark#startup+idle+pan+zoom+input+redraw+cycles+replay"],
  });
  write("scripts/test-inventory.json", inventory);
  write("scripts/benchmark.py", "");
  write("scripts/smoke.sh", "echo planted-private\necho 'Benchmark unavailable lock'\nexit 78\n");
  commit();
  const result = run({}, ["--local", "benchmark"]);
  assert.equal(result.status, 78);
  assert.equal(result.report.groups[0].reason, "benchmark setup=lock");
});

test("a verified failure stops the campaign, records the untouched suffix and cannot authorize a pass", async (t) => {
  const { write, suite, commit, run } = project(t);
  const inventory = JSON.stringify({
    desktop: ["desktop/test/sample.test.mjs#sum"],
    delivery: ["scripts/not-run.test.mjs#later"],
  });
  write("scripts/test-inventory.json", inventory);
  write("scripts/not-run.test.mjs", 'import test from "node:test"; test("later",()=>{});');
  suite('test("sum",()=>assert.fail("planted-private"));');
  commit();
  const env = {
    AG_TEST_INVENTORY: createHash("sha256").update(inventory).digest("hex"),
    AG_TEST_GROUPS: "desktop,delivery",
  };
  const { output, status, report } = run(env, ["--isolated"]);
  assert.equal(status, 42, output);
  assert.match(output, /^NOT RUN delivery$/m);
  assert.deepEqual(report.groups.map(g => g.name), ["desktop"]);
  const { verify } = await import("./feature-tests/contract.mjs");
  const g = report.groups[0];
  const plan = {
    nonce: report.nonce, context: report.context,
    expected: {desktop: g.expected}, required: ["desktop","delivery"],
  };
  assert.equal(verify(plan, JSON.stringify(report)), 42);
  assert.equal(verify(plan, JSON.stringify({...report, unexecuted: []})), 78);
  Object.assign(g, {exit: 0, status: "PASS", passed: g.expected, failed: []});
  assert.equal(verify(plan, JSON.stringify(report)), 78);
  suite('test("sum",()=>assert.equal(2+2,4));');
  commit();
  const next = run(env, ["--isolated"]);
  assert.equal(next.status, 0, next.output);
  assert.match(next.output, /^PASS delivery 1\/1/m);
});

test("a repeated minimum identity cannot stand in for two reviewed assertions", (t) => {
  const { write, commit, run } = project(t);
  const inventory = JSON.stringify({ desktop: Array(2).fill("desktop/test/sample.test.mjs#sum") });
  write("scripts/test-inventory.json", inventory);
  commit();
  const result = run({ AG_TEST_INVENTORY: createHash("sha256").update(inventory).digest("hex") });
  assert.equal(result.status, 78, result.output);
  assert.match(result.output, /inventory/);
});

test("Python test body errors request repair while missing prerequisites stop verification", (t) => {
  const { write, commit, run } = project(t);
  write("scripts/test-inventory.json", JSON.stringify({ python: ["test_case.Check.test_case"] }));
  for (const [body, expected] of [
    ['self.fail("planted-private")', 42],
    ['raise KeyError("planted-private")', 42],
    ['raise TypeError("planted-private")', 42],
    ['raise ValueError("planted-private")', 42],
    ['raise FileNotFoundError("tool")', 78],
    ['import missing_dependency_for_fixture', 78],
    ['pass\n def setUp(self): self.fail()', 78],
    ['pass\n def setUp(self): raise TypeError("broken setup")', 78],
    ['pass\n def tearDown(self): raise ValueError("broken teardown")', 78],
    ['pass', 0],
  ]) {
    write("scripts/test_case.py", "import unittest\nclass Check(unittest.TestCase):\n def test_case(self): " + body + "\n");
    commit();
    const { output, status } = run({}, ["--local", "python"]);
    assert.equal(status, expected, output);
    assert.equal(output.includes("REPAIR python"), expected === 42);
  }
});
