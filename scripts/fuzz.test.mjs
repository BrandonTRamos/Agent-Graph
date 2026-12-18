import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  mkdtempSync,
  rmSync,
  cpSync,
  writeFileSync,
  readFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

function fixture(t) {
  const dir = mkdtempSync(join(tmpdir(), "mutation-"));
  t.after(() => rmSync(dir, { force: true, recursive: true }));
  cpSync("scripts/fuzz", dir, { recursive: true });
  const run = () =>
    spawnSync(
      process.execPath,
      [
        "--input-type=module",
        "-e",
        'import {cases} from "./cases.mjs"; console.log(cases("graph","12345678").length);',
      ],
      { cwd: dir, encoding: "utf8" },
    );
  assert.equal(run().stdout, "22\n");
  return { dir, run };
}
test("an empty fuzz corpus cannot qualify", (t) => {
  const { dir, run } = fixture(t);
  writeFileSync(join(dir, "corpus.json"), '{"graph":[]}');
  assert.match(run().stderr, /incomplete corpus/);
});
test("zero generated examples cannot qualify", (t) => {
  const { dir, run } = fixture(t);
  const path = join(dir, "cases.mjs");
  writeFileSync(
    path,
    readFileSync(path, "utf8").replace(/length:\s*16/, "length: 0"),
  );
  assert.match(run().stderr, /incomplete campaign/);
});
test("a stalled fuzz target cannot report success", async (t) => {
  const { execute } = await import("./feature-tests/process.mjs");
  const { dir } = fixture(t);
  const child = await execute(
    [process.execPath, "-e", "setInterval(()=>{},1000)"],
    dir,
    100,
    dir,
  );
  assert.equal(child.reason, "timeout");
  assert.equal(child.signal, "SIGKILL");
});
function workerFixture(t) {
  const { dir } = fixture(t);
  const repo = join(dir, "repo");
  cpSync("scripts/fuzz", join(repo, "scripts/fuzz"), { recursive: true });
  for (const path of [
    "desktop/src/editor/definition.ts",
    "desktop/src/replayState.ts",
    "desktop/src/evidence.ts",
    "desktop/test/fixtures",
    "desktop/test/runs.ts",
    "desktop/package.json",
  ])
    cpSync(path, join(repo, path), { recursive: true });
  return repo;
}
test("a broken insert is detected and reduced to a replayable graph", (t) => {
  const repo = workerFixture(t);
  const path = join(repo, "desktop/src/editor/definition.ts");
  const good = readFileSync(path, "utf8");
  writeFileSync(path, good.replace("next: defaults", "next: []"));
  const run = (recipe) =>
    spawnSync(
      process.execPath,
      ["scripts/fuzz/worker.mjs", "graph", "12345678", "unused", recipe],
      { cwd: repo, encoding: "utf8" },
    );
  const bad = run("0-4-16-2");
  assert.equal(bad.status, 1);
  const [result] = JSON.parse(bad.stdout);
  assert.equal(result.failure, "reachability");
  assert.deepEqual(result.smallest, [0, 0, 0, 0]);
  assert.equal(
    JSON.parse(run(result.smallest.join("-")).stdout)[0].failure,
    "reachability",
  );
});
test("the candidate runner requires a reviewed fixed and generated plan for every fuzz target", async () => {
  const { discover } = await import("./feature-tests/suites.mjs");
  const plan = await discover("fuzz", () =>
    assert.fail("listing should not compile"),
  );
  assert.equal(plan.length, 4);
  for (const shard of plan) {
    assert.ok(shard.ids.some((id) => id.includes("/fixed-")));
    assert.equal(
      shard.ids.filter((id) => id.includes("/generated-")).length,
      16,
    );
  }
});
test("a skipped Replay property makes the campaign incomplete", (t) => {
  const repo = workerFixture(t);
  const path = join(repo, "scripts/fuzz/check.mjs");
  writeFileSync(
    path,
    readFileSync(path, "utf8").replace(
      "prefixes(story.run, story.events);",
      "",
    ),
  );
  const skipped = spawnSync(
    process.execPath,
    ["scripts/fuzz/worker.mjs", "replay", "12345678", "unused"],
    { cwd: repo, encoding: "utf8" },
  );
  assert.notEqual(skipped.status, 0);
  assert.match(skipped.stderr, /missing property/);
  assert.equal(skipped.stdout, "");
});
