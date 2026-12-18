import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import {
  chmodSync,
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { desktopChecks } from "./desktop-checks.mjs";
import { rustChecks } from "./rust-checks.mjs";

desktopChecks(project);
rustChecks(project);

// Run the public command on a real, disposable desktop project, using CI's locked install.
function project(t) {
  const scratch = mkdtempSync(join(tmpdir(), "quality-test-"));
  t.after(() => rmSync(scratch, { recursive: true, force: true }));
  const cwd = join(scratch, "project");
  const path = (name) => join(cwd, name);
  const write = (name, data) => writeFileSync(path(name), data);
  mkdirSync(path("desktop/src"), { recursive: true });
  mkdirSync(path("scripts"));
  for (const file of [
    "scripts/quality",
    "scripts/checks",
    "desktop/tsconfig.json",
    "desktop/eslint.config.mjs",
    "desktop/package-lock.json",
    "desktop/package.json",
  ]) {
    cpSync(file, path(file), { recursive: true });
  }
  symlinkSync(join(process.cwd(), "desktop/node_modules"), path("desktop/node_modules"));
  write(".gitignore", "desktop/node_modules\n/target/\n");
  mkdirSync(path("local-api/src"), { recursive: true });
  write("Cargo.toml", '[workspace]\nmembers = ["local-api"]\nresolver = "2"\n');
  write("local-api/Cargo.toml", '[package]\nname = "fixture"\nversion = "0.1.0"\nedition = "2024"\n');
  write("local-api/src/lib.rs", "pub fn ready() {}\n");
  write("Cargo.lock", 'version = 4\n[[package]]\nname = "fixture"\nversion = "0.1.0"\n');
  write("desktop/src/demo.ts", "export const count: number = 1;\n");
  const git = (...args) => execFileSync("git", args, { cwd, encoding: "utf8" }).trim();
  git("init", "-q");
  git("add", ".");
  git("-c", "user.name=Test", "-c", "user.email=test@example.org", "commit", "-qm", "fixture");
  const revision = git("rev-parse", "HEAD");
  const run = (env = {}) => {
    const result = spawnSync("scripts/quality", [], {
      cwd,
      encoding: "utf8",
      env: {
        ...process.env,
        TMPDIR: scratch,
        GITHUB_ACTIONS: "",
        GITHUB_SHA: "",
        GITHUB_STEP_SUMMARY: "",
        ...env,
      },
    });
    assert.ifError(result.error);
    assert.equal(result.stderr, "");
    assert.ok(result.stdout.trim().split("\n").length < 20);
    assert.match(result.stdout, /Rerun scripts\/quality/);
    const evidence = result.stdout.match(/^Evidence (.+)$/m)?.[1];
    assert.ok(evidence, result.stdout);
    assert.ok(evidence.startsWith(scratch + "/quality-"));
    assert.equal(statSync(evidence).mode & 0o777, 0o600);
    return {
      status: result.status,
      output: result.stdout,
      evidence,
      report: readFileSync(evidence, "utf8"),
    };
  };
  return { path, write, git, run, revision };
}

test("strict desktop check identifies the checkout and saves positive evidence outside it", (t) => {
  const { git, revision, run } = project(t);
  const result = run();
  assert.equal(result.status, 0, result.output);
  assert.ok(result.output.includes(revision));
  assert.match(result.output, /clean/);
  assert.match(result.report, /PASS TypeScript.*1 file/);
  assert.match(result.report, /PASS ESLint \(1 file/);
  assert.match(result.report, /PASS Prettier \([1-9]\d* files/);
  assert.match(result.report, /PASS rustfmt.*1 file/);
  assert.match(result.report, /PASS Clippy.*1 target/);
  assert.deepEqual(result.output.match(/^PASS \w+/gm), [
    "PASS TypeScript",
    "PASS ESLint",
    "PASS Prettier",
    "PASS rustfmt",
    "PASS Clippy",
  ]);
  assert.match(result.output, /^5\/5 checks passed$/m);
  assert.equal(git("status", "--porcelain"), "");
});

test("strict type mismatch preserves staged and unstaged edits, then passes after correction", (t) => {
  const { git, path, run, write } = project(t);
  const file = "desktop/src/demo.ts";
  const good = "export const count: number = 7;\n";
  write(file, good);
  git("add", file);
  const bad = "export const count: number = null;\n";
  write(file, bad);
  const result = run();
  assert.equal(result.status, 2);
  assert.match(result.output, /local modifications/);
  assert.match(result.output, /FAIL TypeScript.*1 finding/);
  assert.match(result.output, /desktop\/src\/demo\.ts:1:14 TS2322/);
  assert.match(result.output, /Match the value to its declared type/);
  assert.equal(git("show", ":" + file), good.trim());
  assert.equal(readFileSync(path(file), "utf8"), bad);
  write(file, good);
  const fixed = run();
  assert.equal(fixed.status, 0, fixed.output);
  assert.notEqual(fixed.evidence, result.evidence);
  assert.doesNotMatch(fixed.report, /TS2322/);
});

test("only the first finding goes to the console and diagnostics cannot inject output", (t) => {
  const { run, write } = project(t);
  const bad = 'export const token: number = "synthetic-private-value";\n';
  write("desktop/src/demo.ts", bad.repeat(20));
  write("desktop/src/zzz\n::error::synthetic-private-value\x1b[1m.ts", bad);
  const { status, output, report } = run();
  assert.equal(status, 2);
  assert.match(output, /desktop\/src\/demo.ts:1:14/);
  assert.doesNotMatch(output, /demo.ts:20:/);
  assert.match(report, /demo.ts:20:14/);
  assert.doesNotMatch(report + output, /synthetic-private-value|::error::|\x1b/);
});

test("missing locked TypeScript cannot reuse a previous pass", (t) => {
  const { path, run } = project(t);
  const previous = run();
  assert.equal(previous.status, 0);
  rmSync(path("desktop/node_modules"));
  const result = run();
  assert.equal(result.status, 78);
  assert.match(result.output, /SETUP TypeScript/);
  assert.match(result.output, /npm --prefix desktop ci/);
  assert.notEqual(result.evidence, previous.evidence);
  assert.doesNotMatch(result.report, /PASS/);
});

test("an empty source selection cannot pass, even with a declaration file", (t) => {
  const { path, run, write } = project(t);
  rmSync(path("desktop/src/demo.ts"));
  write("desktop/src/demo.d.ts", "declare const demo: number;\n");
  const result = run();
  assert.equal(result.status, 78);
  assert.match(result.output, /SETUP TypeScript.*desktop\/src/);
});

test("a dirty or stale Actions revision fails before accepting evidence", (t) => {
  const { revision, run, write } = project(t);
  const ci = { GITHUB_ACTIONS: "true", GITHUB_SHA: revision };
  assert.equal(run(ci).status, 0);
  const stale = run({ ...ci, GITHUB_SHA: "0".repeat(40) });
  assert.equal(stale.status, 78);
  assert.match(stale.output, /SETUP.*revision/);
  write("untracked", "local edits");
  const dirty = run(ci);
  assert.equal(dirty.status, 78);
  assert.match(dirty.output, /local modifications/);
});

test("incomplete, interrupted or failed Git inspection cannot certify a checkout", (t) => {
  const { path, run, write } = project(t);
  for (const [command, status] of [
    ["exit 0", 78],
    ["kill -TERM $$", 143],
    ["exit 37", 37],
  ]) {
    write("git", "#!/bin/sh\necho synthetic-private-value >&2\n" + command + "\n");
    chmodSync(path("git"), 0o700);
    const result = run({ PATH: path("") + ":" + process.env.PATH });
    assert.equal(result.status, status);
    assert.match(result.output, /SETUP Git/);
    assert.doesNotMatch(result.output + result.report, /synthetic-private-value|PASS/);
  }
});

test("failure to save evidence blocks a pass and preserves an existing failure", (t) => {
  const { path, write } = project(t);
  for (const [value, status] of [
    ["1", 78],
    ["null", 2],
  ]) {
    write("desktop/src/demo.ts", "export const count: number = " + value + ";\n");
    const result = spawnSync("scripts/quality", [], {
      cwd: path(""),
      encoding: "utf8",
      env: { ...process.env, GITHUB_ACTIONS: "", TMPDIR: path("missing") },
    });
    assert.equal(result.status, status);
    assert.equal(result.stderr, "");
    assert.match(result.stdout, /SETUP.*evidence/);
    if (status === 2) assert.match(result.stdout, /TS2322/);
  }
});

test("committed violations have the same rule, status and revision locally and on Actions", (t) => {
  const { git, run, write } = project(t);
  write("desktop/src/demo.ts", "export const count: number = null;\n");
  git("-c", "user.name=Test", "-c", "user.email=test@example.org", "commit", "-qam", "violation");
  const local = run();
  const ci = run({ GITHUB_ACTIONS: "true", GITHUB_SHA: git("rev-parse", "HEAD") });
  assert.equal(local.status, 2);
  assert.equal(ci.status, local.status);
  assert.match(local.report, /TS2322/);
  assert.equal(ci.report, local.report);
});

test("missing Node has an actionable setup error before checks can start", (t) => {
  const { path } = project(t);
  const result = spawnSync("scripts/quality", [], {
    cwd: path(""),
    env: { PATH: path("missing") },
    encoding: "utf8",
  });
  assert.equal(result.status, 127);
  assert.match(result.stdout, /SETUP.*Node.*22.24.0/);
});

test("a partially selected desktop cannot hide an unchecked source file", (t) => {
  const { run, write } = project(t);
  write("desktop/src/other.ts", "export const bad: number = null;\n");
  write(
    "desktop/tsconfig.json",
    '{"compilerOptions":{"skipLibCheck":true},"files":["src/demo.ts"]}',
  );
  const result = run();
  assert.equal(result.status, 78);
  assert.match(result.output, /SETUP TypeScript.*desktop\/src/);
});

test("compiler tracing and incremental settings cannot leak output or write build metadata", (t) => {
  const { path, run, write } = project(t);
  write(
    "desktop/tsconfig.json",
    JSON.stringify({
      compilerOptions: { traceResolution: true, incremental: true, skipLibCheck: true },
      include: ["src"],
    }),
  );
  write("desktop/src/demo.ts", 'import missing from "synthetic-private-value";\n');
  const { output, report, status } = run();
  assert.equal(status, 2);
  assert.match(report, /TS2307/);
  assert.doesNotMatch(output + report, /synthetic-private-value/);
  assert.ok(!existsSync(path("desktop/tsconfig.tsbuildinfo")));
});

test("delivery-quality.json repair matches the Developer Workflow on the proposed revision", (t) => {
  const fixture = JSON.parse(readFileSync("service/tests/fixtures/delivery-quality.json"));
  const { git, run, write } = project(t);
  const proposed = execFileSync("git", ["rev-parse", "HEAD"], { encoding: "utf8" }).trim();
  // Start both probes from the committed checkout, including the actual Rust
  // targets, while reusing the ignored install and the local Clippy cache.
  git("fetch", "--no-tags", "--update-shallow", process.cwd(), "HEAD");
  git("reset", "--hard", "FETCH_HEAD");
  assert.equal(git("rev-parse", "HEAD"), proposed);
  write(".git/info/exclude", "/desktop/node_modules\n");
  for (const [variant, status] of [["bad", 1], ["fixed", 0]]) {
    write(fixture.path, fixture[variant]);
    git("add", fixture.path);
    git("-c", "user.name=Test", "-c", "user.email=test@example.org", "commit", "-qm", variant);
    const head = git("rev-parse", "HEAD");
    const result = run({
      GITHUB_ACTIONS: process.env.GITHUB_ACTIONS || "",
      GITHUB_SHA: head,
      CARGO_TARGET_DIR: join(process.cwd(), "target/quality"),
    });
    assert.equal(result.status, status, result.output);
    assert.equal(git("status", "--porcelain"), "");
    assert.ok(result.report.startsWith(`Quality at ${head} (clean)\n`));
    assert.ok(result.output.startsWith(result.report));
    if (status) {
      assert.ok(result.report.includes(fixture.finding));
      assert.match(result.report, /FAIL ESLint .*1 finding, exit 1\)/);
      assert.match(result.report, /1\/5 checks passed/);
    } else {
      assert.match(result.report, /5\/5 checks passed/);
    }
    t.diagnostic(`${variant} on ${proposed}\n${result.report}`);
  }
});

test("unsupported or broken Node stops safely before loading the checks", (t) => {
  const { path, write } = project(t);
  for (const [probe, status] of [["echo v18.19.1", 78], ["exit 37", 37]]) {
    write("node", `#!/bin/sh
echo private-tool-output >&2
test "$1" = --version || exit 99
${probe}
`);
    chmodSync(path("node"), 0o700);
    const result = spawnSync("scripts/quality", [], {
      cwd: path(""),
      env: { PATH: path("") },
      encoding: "utf8",
    });
    assert.equal(result.status, status);
    assert.equal(result.stderr, "");
    assert.equal(result.stdout, "SETUP Install Node 22.24.0 and rerun scripts/quality.\n");
  }
});

test("checkout changes invalidate failing evidence and keep the tool status", (t) => {
  const { git, run, write } = project(t);
  write("desktop/src/demo.ts", "export const value: any = 1;\n");
  const config = readFileSync("desktop/eslint.config.mjs", "utf8");
  for (const command of ["touch extra", "git -c user.name=Test -c user.email=test@example.org commit --allow-empty -qm move"]) {
    write("desktop/eslint.config.mjs", config + `\nimport { execSync } from "node:child_process"; execSync("${command}");\n`);
    const before = git("rev-parse", "HEAD");
    const result = run();
    assert.equal(result.status, 1, result.output);
    assert.match(result.report, /SETUP Git .*checkout changed/);
    assert.doesNotMatch(result.report, /FAIL|no-explicit-any/);
    if (command.startsWith("git")) assert.notEqual(git("rev-parse", "HEAD"), before);
  }
});

test("desktop checks select tracked and new files, omitting ignored drafts and directories", (t) => {
  const { path, write, run } = project(t);
  write(".gitignore", "desktop/node_modules\n/target/\nignored.*\ndemo.ts\n");
  const draft = "const ignored: number = null;\n";
  write("desktop/src/ignored.ts", draft);
  write("desktop/src/ignored.js", "window.__TAURI_INTERNALS__.invoke();\n");
  write("desktop/src/ignored.css", "a {\n");
  mkdirSync(path("desktop/src/folder.js"));
  mkdirSync(path("desktop/test"));
  mkdirSync(path("desktop/test/folder.css"));
  symlinkSync("ignored.js", path("desktop/src/link.js"));
  write("desktop/src/folder.js/new.ts", "export const n: number = 1;\n");
  write("desktop/test/new.js", "export const text = 1;\n");
  const result = run();
  assert.equal(result.status, 0, result.output);
  assert.match(result.report, /TypeScript \(2 files\)/);
  assert.match(result.report, /ESLint \(3 files\)/);
  assert.match(result.report, /Prettier \(6 files\)/);
  assert.equal(readFileSync(path("desktop/src/ignored.ts"), "utf8"), draft);
});

test("Git filtering does not hide missing explicit TypeScript inputs", (t) => {
  const { run, write } = project(t);
  write(
    "desktop/tsconfig.json",
    '{"compilerOptions":{"skipLibCheck":true},"files":["src/demo.ts","src/missing.ts"]}',
  );
  const result = run();
  assert.equal(result.status, 2, result.output);
  assert.match(result.report, /TS6053/);
});

test("the Workflow can return six sanitized findings in one repair pass", (t) => {
  const { run, write } = project(t);
  write("desktop/src/demo.ts", Array.from({length: 9}, (_, i) =>
    `export const count${i}: number = "private-value";\n`).join(""));
  const { status, output, report } = run({ AGENT_GRAPH_QUALITY_BATCH: "1" });
  assert.equal(status, 2);
  assert.match(output, /9 findings/);
  assert.equal(output.match(/TS2322/g)?.length, 6);
  assert.equal(report.match(/TS2322/g)?.length, 9);
  assert.doesNotMatch(report + output, /private-value/);
});
