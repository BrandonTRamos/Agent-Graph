// Maintainer exercise. Compile mutations only in a disposable local clone
// with a separate Cargo target. Never send output from git or Cargo to a prompt.
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { readFileSync, writeFileSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const root = mkdtempSync(join(tmpdir(), "sensitivity-"));
const cwd = join(root, "repo");
const env = {
  ...process.env,
  CARGO_TARGET_DIR: join(root, "build"),
  TMPDIR: root,
  CARGO_NET_OFFLINE: "true",
  GIT_CONFIG_GLOBAL: "/dev/null",
  GIT_CONFIG_NOSYSTEM: "1",
};
const git = (dir, ...args) =>
  execFileSync(
    "git",
    ["-c", "user.name=Fixture", "-c", "user.email=test@example.org", ...args],
    { cwd: dir, env, encoding: "utf8", stdio: "pipe" },
  ).trim();
const run = (args, expected) => {
  const child = spawnSync(process.execPath, args, {
    cwd,
    env,
    encoding: "utf8",
    timeout: 1250000,
  });
  assert.equal(child.status, expected);
  return child.stdout;
};
const runner = ["scripts/feature-tests.mjs", "--local", "fuzz"];
function mutate(path, from, to) {
  const file = join(cwd, path);
  const source = readFileSync(file, "utf8");
  const changed = source.replace(from, to);
  assert.notEqual(changed, source);
  writeFileSync(file, changed);
  git(cwd, "commit", "-qam", "inject defect");
}
function restore() {
  git(cwd, "restore", "--source=" + head, "--worktree", ".");
  git(cwd, "commit", "-qam", "restore candidate");
}
function detect(target, property) {
  const args = [...runner, "/" + target + "/"];
  const bad = run(args, 42);
  const command = bad
    .split("\n")
    .find((line) =>
      line.startsWith(
        "REPAIR fuzz " + property + " node scripts/fuzz/replay.mjs ",
      ),
    );
  assert.ok(command);
  const replay = command.split(" ").slice(4);
  assert.match(run(replay, 1), /^FAIL /);
  const evidence = JSON.parse(readFileSync(bad.match(/^Evidence (.+)$/m)[1]));
  const [campaign] = evidence.groups[0].campaigns;
  assert.equal(campaign.seed, git(cwd, "rev-parse", "HEAD"));
  const { original, smallest } = campaign.failures[0];
  assert.notDeepEqual(original, smallest);
  assert.equal(replay.at(-1), smallest.join("-"));
  restore();
  assert.match(run(replay, 0), /^PASS /);
  assert.match(run(args, 0), /^PASS fuzz /m);
  console.log(
    target,
    property,
    original.join("-"),
    "->",
    smallest.join("-"),
    "42, replay 1, corrected 0",
  );
}
const head = git(process.cwd(), "rev-parse", "HEAD");
try {
  git(
    root,
    "clone",
    "--local",
    "--no-hardlinks",
    "--no-checkout",
    "--template=",
    process.cwd(),
    cwd,
  );
  git(cwd, "checkout", "--detach", head);
  mutate("desktop/src/editor/definition.ts", "next: defaults", "next: []");
  detect("graph", "reachability");
  mutate(
    "service/src/workflow/check.rs",
    'from == "integer" && to == "number"',
    'from == "integer" && to == "number" || from == "string" && to == "integer"',
  );
  detect("input", "validation");
  for (const [label, path, from, to] of [
    [
      "empty corpus",
      "corpus.json",
      /"graph": \[[\s\S]*?\n  \],/,
      '"graph": [],',
    ],
    ["zero generated", "cases.mjs", "length: 16", "length: 0"],
    ["timeout", "worker.mjs", "const rows =", "while (true) {}\nconst rows ="],
  ]) {
    if (label === "timeout") mutate("scripts/fuzz/suite.mjs", "60000", "500");
    mutate("scripts/fuzz/" + path, from, to);
    const stopped = run([...runner, "/replay/"], 78);
    assert.match(stopped, /SETUP/);
    if (label === "timeout") assert.match(stopped, /timeout/);
    assert.doesNotMatch(stopped, /^Verified |^REPAIR /m);
    restore();
    console.log(label, "78");
  }
} finally {
  rmSync(root, { recursive: true, force: true });
}
