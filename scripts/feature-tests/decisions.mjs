// Each shard runs in a private source copy. Only dependencies compiled in
// this invocation's scratch directory can be reused across Rust faults.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash, randomUUID } from "node:crypto";
import {
  mkdtempSync,
  realpathSync,
  readFileSync,
  cpSync,
  rmSync,
  readlinkSync,
  lstatSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve, isAbsolute } from "node:path";

const unit = "workflow::decisions::";
const service = ["--bin", "agent-graph-service"];
const probes = {
  graph: [
    "desktop/src/editor/definition.ts",
    'next.loop.onLimit = "pause"',
    'next.loop.onLimit = "fail"',
    "definition",
    "removing a terminal limit fallback keeps the Loop and pauses on exhaustion",
  ],
  run: [
    "desktop/src/canvas/runState.ts",
    '["succeeded", "failed"].includes(scope.status)',
    '["succeeded"].includes(scope.status)',
    "runState",
    "a Run that ended skips the Steps it never reached",
  ],
  replay: [
    "desktop/src/replayState.ts",
    "result.finishedAt === e.at",
    "true",
    "evidence",
    "Replay requires a visible matching completion before revealing a result",
  ],
  attempt: [
    "desktop/src/Inspector.tsx",
    "attempts.find((a) => attemptId(a) === selected) ??",
    "",
    "effects",
    "a pinned Attempt survives Watch updates and yields when restricted",
  ],
  "boundary-visibility": [
    "desktop/src/evidence.ts",
    "return restricted(s) || (a && restricted(a));",
    "return restricted(s);",
    "evidence",
    "Replay drops withdrawn history while retaining public siblings and masking nested evidence",
  ],
  "boundary-classification": [
    "service/src/workspace.rs",
    'result["generated"] = json!(generated);',
    'result["generated"] = json!(tree == "ignored");',
    ["--test", "commands"],
    "boundaries::only_verified_outputs_are_disposable_after_merge",
  ],
  activity: [
    "desktop/src/evidence.ts",
    "&& (a.iteration ?? 1) === iteration",
    "",
    "evidence",
    "a reconnect hides only the restricted Attempt in the matching Iteration",
  ],
  redaction: [
    "desktop/src/evidence.ts",
    "&& restricted(value)",
    "&& false",
    "evidence",
    "evidence preserves empty and false values while masking nested secrets",
  ],
  watch: [
    "desktop/src/service.ts",
    " || snapshot.cursor < after",
    "",
    "effects",
    "Watch rejects stale frames and restricted decisions after a failed request",
  ],
  request: [
    "local-api/src/lib.rs",
    "#[serde(deny_unknown_fields)]",
    "",
    ["--test", "replies"],
    "start_requests_default_to_isolation_and_reject_unknown_fields",
  ],
  reply: [
    "local-api/src/lib.rs",
    'reply["error"]',
    'reply["ignored"]',
    ["--lib"],
    "tests::replies_distinguish_empty_results_service_errors_and_invalid_json",
  ],
  validation: [
    "service/src/workflow/check.rs",
    "visited.contains(&n)",
    "true",
    service,
    unit + "every_step_requires_a_path_from_the_start",
  ],
  reference: [
    "service/src/workflow/check.rs",
    "self.certain.contains(path)",
    "true",
    service,
    unit + "optional_references_require_a_typed_default",
  ],
  route: [
    "service/src/run/graph.rs",
    'actual.or_else(|| rule.get("fallback"))',
    'rule.get("fallback").or(actual)',
    service,
    unit + "explicit_false_beats_route_and_result_defaults",
  ],
  "service-route": [
    "service/src/run/graph.rs",
    'value == rule.get("equals")',
    'value != rule.get("equals")',
    ["--test", "mcp"],
    "competing_editors_preserve_the_running_route_and_watch_agrees_after_restart",
  ],
  "service-stale": [
    "service/src/run/review.rs",
    'execution::inspect_git(ws, &["rev-parse", "HEAD"])? == head',
    "true",
    ["--test", "reviews"],
    "moving_candidate_during_review_blocks_approval_and_new_head_needs_fresh_sessions",
  ],
  "service-duplicate": [
    "service/src/github/mod.rs",
    'journal.begin("create")?',
    'journal.begin("create").is_ok()',
    ["--test", "github"],
    "interrupted_create_reconciles_after_restart_and_updates_same_issue",
  ],
  approval: [
    "service/src/approval.rs",
    "strip_steps(body);",
    "let _ = body;",
    service,
    unit + "approval_ignores_nested_presentation_but_retains_executable_names",
  ],
  retry: [
    "service/src/run/recovery.rs",
    "prior < limit",
    "prior <= limit",
    service,
    unit + "retry_budget_counts_retries_and_waits_for_the_deadline",
  ],
  cleanup: [
    "service/src/run.rs",
    '&& args["reviewedHead"] == head',
    "",
    service,
    unit + "cleanup_requires_exact_broker_merge_evidence",
  ],
  terminal: [
    "service/src/execution/redaction.rs",
    "|| continuation ||",
    "||",
    service,
    "execution::redaction::tests::multiline_secrets_are_filtered_even_across_reads",
  ],
  release: [
    "service/src/github/release.rs",
    "&& !steps.is_empty() &&",
    "&&",
    service,
    "github::release::tests::exact_amplify_job_and_every_step_must_succeed",
  ],
  review: [
    "service/src/run/review.rs",
    "reports.iter().all(",
    "reports.iter().any(",
    ["--test", "reviews"],
    "overlapping_fresh_read_only_sessions_return_attributed_split_decision",
  ],

  generation: [
    "service/src/authority.rs",
    "a.generation == self.generation",
    "a.generation != self.generation",
    service,
    "authority::tests::override_and_watch_require_both_source_and_generation",
  ],
  override: [
    "service/src/authority.rs",
    "self.level >= Level::Override",
    "self.level >= Level::Operate",
    service,
    "authority::tests::override_and_watch_require_both_source_and_generation",
  ],
  scope: [
    "service/src/authority.rs",
    "self.source == key",
    "self.source != key",
    service,
    "authority::tests::authoring_and_run_levels_are_independent_and_source_scoped",
  ],
  fullAccess: [
    "service/src/approval.rs",
    "self.full_access && self.pending.is_none()",
    "self.full_access",
    service,
    "approval::scope_tests::remembered_access_is_revision_bound_and_suspended_during_a_gate",
  ],
  budget: [
    "service/src/run/recovery.rs",
    "attempt.outputs = None;",
    "let _ = &attempt.outputs;",
    service,
    "run::recovery::tests::malformed_results_are_discarded_before_retry_or_fallback",
  ],
  reset: [
    "service/src/run/recovery.rs",
    ".max(reset_at.unwrap_or(0))",
    ".min(reset_at.unwrap_or(0))",
    service,
    "run::recovery::tests::retry_waits_for_both_provider_reset_and_local_delay",
  ],
  resume: [
    "service/src/run/parallel.rs",
    "&& attempt.outputs.is_some()",
    "&& attempt.outputs.is_none()",
    service,
    "run::parallel::tests::cancellation_resumes_saved_results_but_restarts_unfinished_work",
  ],
  socket: [
    "service/src/execution/sandbox.rs",
    "0x15, 0, 5, libc::AF_UNIX",
    "0x15, 0, 5, libc::AF_INET",
    service,
    "execution::sandbox::tests::sdk_socket_pairs_and_test_network_exceptions_are_narrow",
  ],
  layout: [
    "desktop/src/canvas/view.ts",
    "MIN_ZOOM = 0.2",
    "MIN_ZOOM = 0.1",
    "view",
    "Fit centers negative bounds and clamps zoom at both extremes",
  ],
};

const identities = new Map(
  Object.keys(probes).map((key) => [key, "fault/" + key]),
);
identities.set("desktop", "coverage/desktop");
identities.set("rust", "coverage/rust");

export function decisionSuites() {
  const token = randomUUID();
  return [...identities].map(([key, id]) => {
    return {
      ids: [id],
      async run(command) {
        const output = await command(
          [process.execPath, import.meta.filename, key, token],
          [0, 1],
        );
        const result = JSON.parse(output);
        assert.equal(result.id, id);
        assert.ok(["passed", "failed"].includes(result.status));
        if (!Object.hasOwn(probes, key)) {
          this.coverage = result.measurements;
        }
        return [[id, result.status]];
      },
    };
  });
}

function check(argv, cwd, allowed = [0]) {
  const { status, stdout, error, signal } = spawnSync(argv[0], argv.slice(1), {
    cwd,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
    maxBuffer: 4 << 20,
  });
  assert.ok(!error && !signal && allowed.includes(status));
  return { status, stdout };
}

function nodeCase(cwd, file, name) {
  const pattern = "^" + name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") + "$";
  const { status, stdout } = check(
    [
      process.execPath,
      "--test",
      "--test-reporter=tap",
      "--test-name-pattern=" + pattern,
      "desktop/test/" + file + ".test.ts",
    ],
    cwd,
    [0, 1],
  );
  const rows = stdout.split("\n");
  assert.ok(
    rows.includes("# tests 1") &&
      rows.includes("# skipped 0") &&
      rows.includes("# todo 0"),
  );
  assert.ok(rows.includes((status ? "not ok " : "ok ") + "1 - " + name));
  if (status) assert.match(stdout, /^  code: 'ERR_ASSERTION'$/m);
  return status === 0;
}

function rustCase(cwd, target, name) {
  const { status, stdout } = check(
    [
      "cargo",
      "test",
      "--offline",
      "--locked",
      "--workspace",
      "--all-features",
      ...target,
      "--",
      "--format",
      "pretty",
      "--color",
      "never",
      "--exact",
      name,
    ],
    cwd,
    [0, 101],
  );
  const rows = stdout.split("\n");
  assert.ok(
    rows.includes("test " + name + " ... " + (status ? "FAILED" : "ok")),
  );
  assert.match(
    stdout,
    status
      ? /^test result: FAILED\. 0 passed; 1 failed; 0 ignored;/m
      : /^test result: ok\. 1 passed; 0 failed; 0 ignored;/m,
  );
  if (status)
    assert.match(stdout, /^assertion (failed:|`left == right` failed)/m);
  return status === 0;
}

function sensitive(cwd, [file, before, after, target, name]) {
  const path = join(cwd, file);
  assert.equal(realpathSync(path), path);
  const text = readFileSync(path, "utf8");
  assert.equal(text.split(before).length, 2);
  writeFileSync(
    path,
    text.replace(before, () => after),
  );
  const run = Array.isArray(target) ? rustCase : nodeCase;
  const survived = run(cwd, target, name);
  writeFileSync(path, text);
  const corrected = run(cwd, target, name);
  return !survived && corrected;
}

function copyDependencies(cwd) {
  const modules = resolve("desktop/node_modules");
  assert.equal(realpathSync(modules), modules);
  const destination = join(cwd, "desktop/node_modules");
  assert.equal(realpathSync(join(cwd, "desktop")), join(cwd, "desktop"));
  cpSync(modules, destination, {
    recursive: true, verbatimSymlinks: true, force: false, errorOnExist: true,
    filter(path) {
      if (lstatSync(path).isSymbolicLink()) {
        assert.ok(!isAbsolute(readlinkSync(path)) && realpathSync(path).startsWith(modules + "/"));
      }
      return true;
    },
  });
}

// CI can run the service unit fault pairs without a nested sandbox or a WebView.
// Share only compiled dependencies. Each probe checks out its own source copy.
if (import.meta.main && process.argv[2] === "--rust-units") {
  const token = randomUUID();
  const scratch = mkdtempSync(join(tmpdir(), "rust-faults-"));
  try {
    for (const [key, probe] of Object.entries(probes)) {
      if (probe[3] !== service) continue;
      console.log("Checking mutation", key);
      const result = spawnSync(process.execPath, [import.meta.filename, key, token], {
        encoding: "utf8",
        env: { ...process.env, TMPDIR: scratch },
      });
      assert.equal(result.status, 0);
      assert.deepEqual(JSON.parse(result.stdout), { id: "fault/" + key, status: "passed" });
    }
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
} else if (import.meta.main) {
  let cwd;
  try {
    const [key, token] = process.argv.slice(2);
    if (token) assert.match(token, /^[0-9a-f-]{36}$/);
    cwd = realpathSync(mkdtempSync(join(tmpdir(), "copy-")));
    check(["git", "checkout-index", "--all", "--prefix=" + cwd + "/"]);
    process.env.CARGO_BUILD_JOBS ??= "6";
    const id = identities.get(key);
    assert.ok(id);
    if (key === "desktop" || typeof probes[key]?.[3] === "string") copyDependencies(cwd);
    // Only the group runner owns a shared target. Standalone probes leave
    // their target in the per-shard directory disposed below.
    process.env.CARGO_TARGET_DIR = token ? join(tmpdir(), token) : join(cwd, "target");
    let passed, measurements;
    if (Object.hasOwn(probes, key)) {
      passed = sensitive(cwd, probes[key]);
    } else {
      const coverage = await import("./coverage.mjs");
      measurements = await coverage[key](cwd, check);
      const baseline = JSON.parse(
        readFileSync(join(import.meta.dirname, "coverage.json")),
      )[key];
      passed = meetsBaseline(baseline, measurements);
    }
    console.log(
      JSON.stringify({
        id,
        status: passed ? "passed" : "failed",
        measurements,
      }),
    );
    process.exitCode = passed ? 0 : 1;
  } catch {
    process.exitCode = 78;
  } finally {
    if (cwd) rmSync(cwd, { recursive: true, force: true });
  }
}

export function meetsBaseline(before, result) {
  assert.ok(Object.keys(before).length);
  for (const [file, row] of Object.entries(before)) {
    assert.ok([2, 4].includes(row.length));
    for (const counts of [row, result[file]]) {
      assert.equal(counts.length, row.length);
      assert.ok(counts.every((n) => Number.isSafeInteger(n) && n >= 0));
      assert.ok(
        counts[0] <= counts[1] &&
          (counts.length === 2 || counts[2] <= counts[3]),
      );
    }
  }
  return Object.entries(before).every(
    ([file, row]) =>
      result[file][0] >= row[0] &&
      (row.length === 2 || result[file][2] >= row[2]),
  );
}

// Recompute coverage verdicts from the saved report, including a focused
// replay that selected just one language. An absent table is inconclusive.
export function verifiedCoverage(group) {
  const baseline = JSON.parse(
    readFileSync(join(import.meta.dirname, "coverage.json")),
  );
  for (const key of ["desktop", "rust"]) {
    const id = createHash("sha256")
      .update("coverage/" + key)
      .digest("hex");
    if (
      group.expected.includes(id) &&
      meetsBaseline(baseline[key], group.coverage) !== group.passed.includes(id)
    )
      return false;
  }
  return true;
}
