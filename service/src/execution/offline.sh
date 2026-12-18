# Embedded by the service. All reads of candidate-controlled content, including
# Git configuration, happen after the mount, network and syscall boundaries.
umask 077
trap 'echo "SETUP Offline test environment or evidence unavailable"; exit 78' EXIT
export LD_LIBRARY_PATH=/sdk/lib
mkdir "$HOME"
for i in llvm-cov llvm-profdata; do "$i" --version | grep -q 'LLVM version 23.1.5-rust-1.100.1-stable'; done
test "$(node --version)" = v22.24.0
test "$(git -C /input rev-parse HEAD)" = "$AG_HEAD"
status=$(git -C /input --no-optional-locks status --porcelain)
test -z "$status"
git clone --quiet --no-local --template= /input /tmp/repo
cd /tmp/repo
git remote remove origin
test "$(git rev-parse HEAD)" = "$AG_HEAD"
if test "${AG_ISOLATION_PROBE-}" = 1; then
  exec /bin/sh scripts/offline/run.sh
fi
code=0
/bin/sh scripts/offline/run.sh >/tmp/summary 2>/tmp/diagnostics || code=$?
test "$code" = 0 || test "$code" = 42 || exit 78
test "$(git rev-parse HEAD)" = "$AG_HEAD"
status=$(git --no-optional-locks status --porcelain)
test -z "$status"
# Reject a successful no-op, a stale result and a truncated report before the
# namespace disappears. Emit only bounded, reconstructed lines for Run history.
node --input-type=module - "$code" 2>/tmp/verification <<'JS'
import {readFileSync, statSync} from "node:fs";
import {createHash} from "node:crypto";
import {deepStrictEqual, ok} from "node:assert";
import {verify} from "./scripts/feature-tests/contract.mjs";
const digest = text => createHash("sha256").update(text).digest("hex");
const read = path => {
  const stat = statSync(path);
  ok(stat.isFile() && stat.size <= 4 << 20);
  return readFileSync(path, "utf8");
};
const env = process.env;
const inventory = read("scripts/test-inventory.json");
ok(digest(inventory) === env.AG_TEST_INVENTORY);
const minimum = JSON.parse(inventory);
const names = Object.keys(minimum);
ok(names.join(",") === env.AG_TEST_GROUPS);
const [, hash, path] = read("/tmp/summary").match(/\nVerified ([a-f0-9]{64})\nEvidence (\/tmp\/feature-[a-f0-9-]{36}\.json)\n$/);
const bytes = read(path);
ok(digest(bytes) === hash);
const report = JSON.parse(bytes);
ok(path === "/tmp/feature-" + report.nonce + ".json");
const context = {...JSON.parse(env.AG_TEST_CONTEXT), head: env.AG_HEAD};
deepStrictEqual(report.groups.map(g => g.name), names);
const plan = JSON.parse(read(path + ".plan"));
deepStrictEqual(plan.context, context);
deepStrictEqual(Object.keys(plan.expected), names);
for (const g of report.groups) {
  ok(/^[a-z][a-z0-9_-]{0,63}$/.test(g.name));
  const identity = id => digest(g.name === "fuzz" ? id + "@" + context.head : id);
  ok(minimum[g.name].length && minimum[g.name].every(id => plan.expected[g.name].includes(identity(id))));
}
const code = Number(process.argv[2]);
ok(verify(plan, bytes) === code);
console.log(JSON.stringify(context));
for (const g of report.groups) {
  console.log(g.status, g.name, g.passed.length + "/" + g.expected.length, g.durationMs + "ms");
  if (g.name === "benchmark" && code !== 78) {
    const {summary} = await import("./scripts/feature-tests/benchmark.mjs");
    console.log(summary(g.measurements));
  }
  if (g.name === "stress") {
    const {stressSummary} = await import("./scripts/feature-tests/stress.mjs");
    for (const schedule of g.schedules) console.log(stressSummary(schedule));
  }
  if (g.name === "fuzz") {
    for (const c of g.campaigns) {
      ok(/^[a-z]+$/.test(c.target) && /^v[0-9]+$/.test(c.version));
      console.log("Fuzz", c.version, c.target, "seed=" + c.seed, "cases=" + c.completed + "/" + c.cases);
    }
    if (g.failed.length) {
      const failure = g.campaigns.find(c => c.failures.length).failures[0];
      ok(/^[a-zA-Z ]{1,32}$/.test(failure.property));
      ok(/^node scripts\/fuzz\/replay\.mjs v[0-9]+ [a-z]+ [0-9-]+$/.test(failure.replay));
      console.log("REPAIR fuzz", failure.property, failure.replay);
    }
  } else if (g.failed.length) {
    const id = g.failed[0].slice(0,16);
    const detail = [];
    if (g.name === "visual") {
      const {artifactLine} = await import("./scripts/visual/artifacts.mjs");
      const frame = g.visual.find(f => f.crop);
      detail.push("view=" + frame.name, "pixels=" + frame.changed, "checks=" + frame.errors.join(","));
      console.log(artifactLine(frame));
    }
    if (g.interaction !== undefined) {
      ok(["installed", "canvas"].includes(g.name) && /^[a-z]{1,24}$/.test(g.interaction));
      detail.push("interaction=" + g.interaction);
    }
    console.log("REPAIR", g.name, ...detail, "replay=" + id, "node scripts/feature-tests.mjs --local", g.name, id);
  }
}
console.log("Verified", hash);
JS
trap - EXIT
exit "$code"
