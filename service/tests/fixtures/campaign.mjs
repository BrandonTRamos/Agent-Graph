// Controlled report producer for the external route matrix only. The simulator
// commits a different run.sh in its disposable base. No switch in the released
// runner selects these samples. These are protocol tests, never qualification.
import { createHash, randomUUID } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { reference, cleanFrame } from "../../../scripts/offline/samples.mjs";
import { fuzzSuites } from "../../../scripts/fuzz/suite.mjs";
import { stressSuites, trace } from "../../../scripts/feature-tests/stress.mjs";
import { visualSuite } from "../../../scripts/feature-tests/visual.mjs";

const git = (...args) => execFileSync("git", args, { encoding: "utf8" }).trim();
if (
  git("log", "-1", "--format=%s", "--", "scripts/offline/run.sh") !==
  "Controlled suite results"
)
  throw Error("Run through the disposable delivery exercise");
const fault = git("log", "-1", "--format=%s").split(" ")[0];
const digest = (text) => createHash("sha256").update(text).digest("hex");
const read = (path) => JSON.parse(readFileSync(path));
const inventory = read("scripts/test-inventory.json");
const head = git("rev-parse", "HEAD");
const context = { ...JSON.parse(process.env.AG_TEST_CONTEXT), head };
const nonce = randomUUID();
const plan = { context, nonce, required: Object.keys(inventory), expected: {} };
const report = { context, nonce, groups: [], unexecuted: [] };
for (const [name, minimum] of Object.entries(inventory)) {
  console.log("START", name);
  const failed = name === fault;
  const ids = name === "visual" ? visualSuite()[0].ids : minimum;
  const expected = ids.map((id) =>
    digest(name === "fuzz" ? id + "@" + head : id),
  );
  plan.expected[name] = [...expected];
  const index = name === "decisions" ? ids.indexOf("fault/layout") : 0;
  const group = {
    name,
    status: failed ? "FAIL" : "PASS",
    exit: failed ? 1 : 0,
    signal: null,
    durationMs: 1,
    expected,
    executed: [...expected],
    passed: expected.filter((_, i) => !failed || index !== i),
    failed: failed ? [expected[index]] : [],
    ignored: [],
    skipped: [],
  };
  report.groups.push(group);
  if (failed && ["canvas", "installed"].includes(name))
    group.interaction = "keyboard";
  if (name === "canvas" && failed) group.interaction = "edit";
  if (name === "decisions") {
    const { desktop, rust } = read("scripts/feature-tests/coverage.json");
    group.coverage = { ...desktop, ...rust };
  }
  if (name === "fuzz") {
    plan.campaigns = group.campaigns = fuzzSuites(head).map(({ campaign }) => ({
      ...campaign,
      durationMs: 1,
      completed: campaign.cases,
    }));
    if (failed)
      group.campaigns[0].failures.push({
        property: "reachability",
        replay: "node scripts/fuzz/replay.mjs v1 graph 0-0-0-0",
      });
  }
  if (name === "stress") {
    const sample = {
      rss: 1024,
      fds: 10,
      processes: 1,
      scratch: 16,
      history: 16,
      workspaces: 1,
    };
    group.schedules = stressSuites(head).map(({ schedule }, i) => {
      const seed = i ? head : "fixed";
      return {
        ...schedule,
        seed,
        checks: 161,
        orphaned: 0,
        peak: sample,
        baseline: sample,
        failures: failed && !i ? ["slow watch"] : [],
        cycles: [0, 1, 2].map((j) => ({
          trace: trace(seed, j),
          durationMs: 10,
          events: 45,
          slowEvents: 21,
          writers: 2,
          branches: 2,
          overlap: 5,
          waves: [6, 6, 6],
          baseline: sample,
          settled: sample,
        })),
      };
    });
  }
  if (name === "visual") {
    group.visual = [
      "edit",
      "large",
      "gate",
      "reviews",
      "failure",
      "replay",
    ].map(cleanFrame);
    if (failed) {
      const expected = "00".repeat(96 * 64 * 3);
      Object.assign(group.visual[0], {
        changed: 1,
        crop: { x: 0, y: 0, expected, actual: "ff" + expected.slice(2) },
      });
    }
  }
  if (name === "benchmark") {
    group.measurements = reference();
    group.durationMs = 85000;
    if (failed) group.measurements.latency.ms[0] = 100;
  }
  if (failed) break;
}
report.unexecuted = plan.required.slice(report.groups.length);
const first = report.groups[0];
switch (fault) {
  case "missing":
    report.groups.pop();
    break;
  case "skip":
    first.skipped.push(first.passed.pop());
    break;
  case "stale":
    report.context = { ...context, head: git("rev-parse", "HEAD^") };
    break;
  case "duplicate":
    first.executed.push(first.executed[0]);
    break;
  case "signal":
    process.kill(process.pid, "SIGTERM");
    break;
  case "dirty":
    writeFileSync("unexpected", "dirty");
    break;
  case "move":
    git("reset", "--hard", "HEAD^");
    break;
}
const file = "/tmp/feature-" + nonce + ".json";
const bytes = fault === "malformed" ? "{" : JSON.stringify(report);
writeFileSync(file, bytes);
writeFileSync(file + ".plan", JSON.stringify(plan));
console.log("Verified", digest(bytes));
console.log("Evidence", file);
process.exitCode = report.groups.some((g) => g.failed.length) ? 42 : 0;
