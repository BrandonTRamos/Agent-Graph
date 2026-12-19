# Embedded by the service. All reads of candidate-controlled content, including
# Git configuration, happen after the mount, network and syscall boundaries.
umask 077
trap 'echo "SETUP Offline test environment or evidence unavailable"; exit 78' EXIT
export LD_LIBRARY_PATH=/sdk/lib
mkdir "$HOME"
for i in llvm-cov llvm-profdata; do "$i" --version | grep -q 'LLVM version 23.1.5-rust-1.100.1-stable'; done
test "$(node --version)" = v22.24.0
# Scope Git restrictions to launcher operations. Nested tests use private remotes.
safe_git() {
  protocol=$1
  shift
  GIT_NO_REPLACE_OBJECTS=1 GIT_ALLOW_PROTOCOL="$protocol" git -c core.hooksPath=/dev/null -c core.fsmonitor=false "$@"
}
clean() {
  test "$(safe_git "" -C "$1" rev-parse HEAD)" = "$AG_HEAD"
  state=$(safe_git "" -C "$1" --no-optional-locks status --porcelain=v2 --branch --untracked-files=all)
  test -z "$(printf '%s\n' "$state" | grep -v '^# ' || :)"
}
clean /input
source_before=$state
safe_git file clone --quiet --no-local --template= /input /tmp/repo
cd /tmp/repo
safe_git "" remote remove origin
clean .
before=$state
if test "${AG_ISOLATION_PROBE-}" = 1; then
  exec /bin/sh scripts/offline/run.sh
fi
# Stream only fixed progress records. All diagnostics and private test data
# stay inside this namespace, including on malformed output and interruption.
code=0
python3 -IS - 2>/tmp/diagnostics <<'PYTHON' || code=$?
import os, re, subprocess, sys
names = os.environ["AG_TEST_GROUPS"].split(",")
if not all(re.fullmatch("[a-z]{1,32}", name) for name in names):
    sys.exit(78)
started = []
with open("/tmp/summary", "xb") as log, subprocess.Popen(
    ["/bin/sh", "scripts/offline/run.sh"], stdout=subprocess.PIPE
) as worker:
    for line in iter(lambda: worker.stdout.readline(4194305), b""):
        if log.tell() + len(line) > 4194304:
            worker.kill()
            sys.exit(78)
        log.write(line)
        if len(started) < len(names) and line == ("START " + names[len(started)] + "\n").encode():
            started.append(names[len(started)])
            print("START", started[-1], flush=True)
        elif line == b"START release\n":
            print("START release", flush=True)
        elif re.fullmatch(rb"Finished [a-z]+ [0-9]+/[0-9]+ [0-9]+ms\n", line):
            if line.split()[1].decode() in started + ["release"]:
                print(line.decode().strip(), flush=True)
        elif re.fullmatch(rb"Stopped [a-z]+ (incomplete|inventory|skipped|unexpected ignore|missing ignore|timeout|interrupted|output limit|tool unavailable|benchmark setup=(lock|renderer|contention)|visual setup=(missing|font|blank|scale|renderer))\n", line):
            if line.split()[1].decode() in started:
                print(line.decode().strip(), flush=True)
        elif re.fullmatch(rb"Stopped (installed|canvas) incomplete interaction="
                          rb"(production|ready|keyboard|save|reopen|reconnect|gate|conflict|connect|correction|"
                          rb"mcp|disconnected|watch|replay|layout|notifications|review|preview|edit|narrow|teardown)"
                          rb"( location=(mcp_smoke|github_steps|typescript_steps|command_steps|desktop_driver|"
                          rb"workflow_editor|composition|editor_journey|monitor|replay)\.py:[1-9][0-9]{0,3})?\n", line):
            if line.split()[1].decode() in started:
                print(line.decode().strip(), flush=True)
        elif re.fullmatch(rb"SETUP (checkout|inventory|incomplete evidence|invalid results|Offline build failed)\n", line):
            print(line.decode().strip(), flush=True)
    code = worker.wait()
    if code not in (0, 42):
        for name in names[len(started):]:
            print("NOT RUN", name)
        sys.exit(78)
    sys.exit(code)
PYTHON
clean /input
test "$state" = "$source_before"
clean .
test "$state" = "$before"
test "$code" = 0 || test "$code" = 42 || exit 78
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
deepStrictEqual(report.groups.map(g => g.name), names.slice(0, report.groups.length));
deepStrictEqual(report.unexecuted, names.slice(report.groups.length));
if (process.argv[2] === "0") deepStrictEqual(report.unexecuted, []);
const rawPlan = read(path + ".plan");
const plan = JSON.parse(rawPlan);
ok(JSON.stringify(plan) === rawPlan);
deepStrictEqual(report.context, context);
deepStrictEqual(plan.context, context);
deepStrictEqual(plan.required, names);
deepStrictEqual(Object.keys(plan.expected).sort(), report.groups.map(g => g.name).sort());
for (const g of report.groups) {
  ok(/^[a-z][a-z0-9_-]{0,63}$/.test(g.name));
  const identity = id => digest(g.name === "fuzz" ? id + "@" + context.head : id);
  ok(Array.isArray(minimum[g.name]) && new Set(minimum[g.name]).size === minimum[g.name].length);
  ok(minimum[g.name].length && minimum[g.name].every(id => plan.expected[g.name].includes(identity(id))));
}
const code = Number(process.argv[2]);
ok(verify(plan, bytes) === code);
ok(report.groups.some(g => g.status === "FAIL") === (code === 42));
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
    // Only frozen, reviewed names may enter feedback. Unreviewed additions
    // retain their opaque replay selector.
    const pinned = minimum[g.name].find(name => digest(name) === g.failed[0]);
    const detail = [];
    if (pinned && !["visual", "installed", "canvas"].includes(g.name))
      detail.push("assertion=" + pinned.replace(/[^a-zA-Z0-9_:.# /+-]/g, "_").slice(0, 180));
    else if (!pinned) detail.push("assertion=" + id);
    if (g.name === "stress") {
      const row = g.schedules.find(s => s.failures.length);
      detail.push("seed=" + row.seed, "check=" + row.failures[0]);
    }
    if (g.name === "benchmark") {
      const {evaluate} = await import("./scripts/feature-tests/benchmark.mjs");
      detail.push("miss=" + evaluate(g.measurements).failures.join(","));
    }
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
for (const name of report.unexecuted) console.log("NOT RUN", name);
console.log("Verified", hash);
JS
trap - EXIT
exit "$code"
