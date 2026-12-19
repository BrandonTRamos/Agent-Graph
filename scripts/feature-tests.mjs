#!/usr/bin/env node
import { execute } from "./feature-tests/process.mjs";
import { createHash, randomUUID } from "node:crypto";
import {
  closeSync,
  mkdtempSync,
  rmSync,
  readFileSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { verify } from "./feature-tests/contract.mjs";
import { discover, git, groups } from "./feature-tests/suites.mjs";

const digest = (value) => createHash("sha256").update(value).digest("hex");
const nonce = randomUUID();
const report = { nonce, groups: [] };
let plan;
const expected = {};
const env = process.env;
const [mode, target, filter, ...extra] = process.argv.slice(2);
const local = mode === "--local";
const isolated = mode === "--isolated" && !target && !filter && !extra.length;
const listing = mode === "--list";
const listed = {};
const file = join(tmpdir(), "feature-" + report.nonce + ".json");
async function check(name, minimum) {
  const start = performance.now();
  const result = {
    name,
    status: "SETUP",
    exit: null,
    signal: null,
    expected: [],
    executed: [],
    passed: [],
    failed: [],
    ignored: [],
    skipped: [],
  };
  report.groups.push(result);
  const scratch = mkdtempSync(join(tmpdir(), "ft-"));
  let exit;
  const command = async (argv, allowed = [0], cwd, limit = Infinity) => {
    const child = await execute(
      argv,
      cwd,
      Math.min(limit, groups[name] * 1000 - (performance.now() - start)),
      scratch,
    );
    exit = child.status;
    if (!result.exit || child.reason || !allowed.includes(exit))
      result.exit = exit;
    result.signal = child.signal;
    if (child.reason) result.reason = child.reason;
    if (child.reason || !allowed.includes(exit)) throw Error();
    return child.stdout;
  };
  try {
    const all = await discover(name, command, report.context?.head);
    if (listing) {
      listed[name] = all.flatMap((s) => s.ids).sort();
      return;
    }
    const identity = (id) =>
      digest(name === "fuzz" ? id + "@" + report.context.head : id);
    const shards = filter
      ? all.filter((s) =>
          s.ids.some(
            (id) => id.includes(filter) || identity(id).startsWith(filter),
          ),
        )
      : all;
    if (!shards.length && filter) {
      result.reason = "zero matches";
      throw Error();
    }
    const ids = shards.flatMap((s) => s.ids);
    result.expected = ids.map(identity);
    if (
      !ids.length ||
      new Set(ids).size !== ids.length ||
      shards.some((s) => !s.ids.length) ||
      !Array.isArray(minimum) ||
      !minimum.length ||
      new Set(minimum).size !== minimum.length ||
      minimum.some((id) => !all.some((s) => s.ids.includes(id)))
    ) {
      result.reason = "inventory";
      throw Error();
    }
    expected[name] = [...result.expected];
    if (name === "stress") result.schedules = shards.map((s) => s.schedule);
    if (name === "fuzz") result.campaigns = shards.map((s) => s.campaign);
    for (const shard of shards) {
      exit = null;
      const rows = await shard.run(command);
      if (shard.measurements) result.measurements = shard.measurements;
      if (shard.visual) result.visual = shard.visual;
      if (shard.interaction) result.interaction = shard.interaction;
      if (shard.coverage)
        Object.assign((result.coverage ??= {}), shard.coverage);
      for (const [id, status] of rows) {
        if (!["passed", "failed", "ignored", "skipped"].includes(status))
          throw Error();
        if (status === "passed" || status === "failed")
          result.executed.push(identity(id));
        result[status].push(identity(id));
      }
      if (
        !Number.isInteger(exit) ||
        rows.some(([, status]) => status === "failed") !== (exit !== 0) ||
        rows.length !== shard.ids.length ||
        new Set(rows.map(([id]) => id)).size !== rows.length ||
        rows.some(([id]) => !shard.ids.includes(id))
      )
        throw Error();
    }
    if (result.skipped.length || result.ignored.length) {
      result.reason = result.skipped.length ? "skipped" : "unexpected ignore";
      throw Error();
    }
    result.status = result.failed.length ? "FAIL" : "PASS";
  } catch (error) {
    if (
      name === "visual" &&
      ["missing", "font", "blank", "scale", "renderer"].includes(
        error.visualSetup,
      )
    )
      result.reason = "visual setup=" + error.visualSetup;
    if (
      name === "benchmark" &&
      ["lock", "renderer", "contention"].includes(error.benchmarkSetup)
    )
      result.reason = "benchmark setup=" + error.benchmarkSetup;
    if (error.incomplete)
      result.reason = "incomplete interaction=" + error.incomplete +
        (error.location ? " location=" + error.location : "");
    if (error.ignoreMismatch) {
      result.reason = error.ignored ? "unexpected ignore" : "missing ignore";
      if (error.ignored) result.ignored.push(digest(error.ignoreMismatch));
    }
    if (/^SIG[A-Z]{2,8}$/.test(error.signal)) result.signal = error.signal;
    if (Number.isInteger(error.exit)) result.exit = error.exit;
    throw error;
  } finally {
    rmSync(scratch, { recursive: true, force: true });
    result.durationMs = Math.ceil(performance.now() - start);
    if (isolated) {
      console.log(
        "Finished",
        name,
        result.passed.length + "/" + result.expected.length,
        result.durationMs + "ms",
      );
      if (result.status === "SETUP")
        console.log(
          "Stopped",
          name,
          result.reason ?? (result.signal ? "interrupted" : "incomplete"),
        );
    }
  }
}

function checkout() {
  const state = git(
    "status",
    "--porcelain=v2",
    "--branch",
    "--untracked-files=all",
  );
  if (
    !state.startsWith(
      "# branch.oid " + report.context.head + "\n# branch.head ",
    ) ||
    /^[^#]/m.test(state)
  ) {
    report.reason = "checkout";
    throw Error();
  }
  return state;
}

function binding() {
  const { workflow, run, iteration, attempt, step } = JSON.parse(
    env.AG_TEST_CONTEXT,
  );
  const head = env.AG_HEAD;
  if (
    !/^[a-f0-9]{64}$/.test(workflow) ||
    !/^[a-f0-9]{40}$/.test(head) ||
    step !== "test" ||
    ![run, iteration, attempt].every((n) => Number.isSafeInteger(n) && n > 0)
  )
    throw Error();
  return { workflow, run, iteration, attempt, step, head };
}

try {
  if (listing) {
    const names = target ? target.split(",") : Object.keys(groups);
    if (filter || names.some((n) => !Object.hasOwn(groups, n))) throw Error();
    for (const name of names) await check(name);
    const text = JSON.stringify(listed, null, 2) + "\n";
    if (Buffer.byteLength(text) > 4 << 20) throw Error();
    writeFileSync(file, text, {
      mode: 0o600,
      flag: "wx",
    });
    console.log(file);
    process.exit(0);
  }
  if (mode && !isolated && (!local || !target || extra.length)) throw Error();
  report.context = local
    ? { local: true, head: git("rev-parse", "HEAD").trim() }
    : binding();
  const before = checkout();
  const contents = readFileSync("scripts/test-inventory.json");
  if (!local && digest(contents) !== env.AG_TEST_INVENTORY) {
    report.reason = "inventory";
    throw Error();
  }
  const inventory = JSON.parse(contents);
  if (!local && Object.keys(inventory).join(",") !== env.AG_TEST_GROUPS) {
    report.reason = "inventory";
    throw Error();
  }
  const required = local ? [target] : env.AG_TEST_GROUPS.split(",");
  if (
    !required.every((name) => Object.hasOwn(groups, name)) ||
    new Set(required).size !== required.length
  )
    throw Error();
  if (required.includes("benchmark") && required.at(-1) !== "benchmark")
    throw Error();
  let release = isolated && env.AG_BUILD_RELEASE === "1";
  for (let index = 0; index < required.length;) {
    const name = required[index];
    if (
      release &&
      ["canvas", "installed", "visual", "benchmark"].includes(name)
    ) {
      console.log("START release");
      const start = performance.now();
      const built = await execute(
        ["sh", "scripts/offline/run.sh", "release"],
        undefined,
        1200000,
        tmpdir(),
      );
      if (built.status !== 0 || built.reason || checkout() !== before) {
        report.reason = "Offline build failed";
        throw Error();
      }
      console.log(
        "Finished release 1/1",
        Math.ceil(performance.now() - start) + "ms",
      );
      release = false;
    }
    if (isolated && name === "benchmark" && env.AG_BENCHMARK_SHARED === "1")
      closeSync(9);
    const batch =
      name === "desktop" && required[index + 1] === "python"
        ? ["desktop", "python"]
        : [name];
    index += batch.length;
    report.unexecuted = required.slice(index);
    if (isolated) for (const group of batch) console.log("START", group);
    const results = await Promise.allSettled(
      batch.map((group) => check(group, inventory[group])),
    );
    if (checkout() !== before) {
      report.reason = "checkout";
      throw Error();
    }
    if (results.some((r) => r.status !== "fulfilled")) throw Error();
    if (report.groups.some((g) => g.status === "FAIL")) break;
  }
  const campaigns = report.groups.find((g) => g.name === "fuzz")?.campaigns;
  plan = { context: report.context, nonce, expected, campaigns, required };
} catch {
  report.reason ??= "incomplete evidence";
}
process.exitCode = 78;
let proof;
try {
  // Give the fixed Linux launcher the discovery plan separately. A report
  // cannot supply the expected set for its own second verification.
  if (isolated && plan)
    writeFileSync(file + ".plan", JSON.stringify(plan), {
      mode: 0o600,
      flag: "wx",
    });
  const bytes = JSON.stringify(report);
  if (bytes.length > 4 << 20) throw Error();
  writeFileSync(file, bytes, { mode: 0o600, flag: "wx" });
  const saved = readFileSync(file, "utf8");
  if (saved !== bytes) throw Error();
  if (plan) process.exitCode = verify(plan, saved);
  if (process.exitCode !== 78) proof = digest(saved);
} catch {
  console.log("SETUP Cannot save private evidence");
  process.exit(78);
}
if (local) console.log("LOCAL");
if (report.context) console.log(JSON.stringify(report.context));
if (!proof) console.log("SETUP", report.reason ?? "invalid results");
for (const group of report.groups) {
  const problem = group.failed[0] ?? group.ignored[0] ?? group.skipped[0];
  console.log(
    group.status,
    group.name,
    group.passed.length + "/" + group.expected.length,
    group.durationMs + "ms",
    "exit=" + group.exit,
    "signal=" + group.signal,
    group.reason ?? "",
    problem ? "replay=" + problem.slice(0, 16) : "",
  );
  if (group.name === "benchmark" && process.exitCode !== 78) {
    const { summary } = await import("./feature-tests/benchmark.mjs");
    console.log(summary(group.measurements));
  }
  if (group.campaigns) {
    for (const c of group.campaigns)
      console.log(
        "Fuzz",
        c.version,
        c.target,
        "seed=" + c.seed,
        "cases=" + c.completed + "/" + c.cases,
      );
  }
  if (process.exitCode === 42 && group.status === "FAIL") {
    if (group.name === "fuzz") {
      const campaign = group.campaigns.find((c) => c.failures.length);
      console.log(
        "REPAIR fuzz",
        campaign.failures[0].property,
        campaign.failures[0].replay,
      );
      continue;
    }
    if (group.name === "visual") {
      const { artifactLine } = await import("./visual/artifacts.mjs");
      const frame = group.visual.find((f) => f.crop);
      console.log("Visual", frame.name, frame.changed, frame.errors.join(","));
      console.log(artifactLine(frame));
    }
    const replay = group.failed[0].slice(0, 16);
    console.log(
      "REPAIR",
      group.name,
      ...(group.interaction ? ["interaction=" + group.interaction] : []),
      "replay=" + replay,
      "node scripts/feature-tests.mjs --local",
      group.name,
      replay,
    );
  } else if (group.status !== "PASS")
    console.log("Rerun node scripts/feature-tests.mjs --local " + group.name);
}
for (const name of report.unexecuted ?? []) console.log("NOT RUN", name);
if (proof) console.log("Verified", proof);
console.log("Evidence " + file);
