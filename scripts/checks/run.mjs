import { eslint, prettier } from "./desktop.mjs";
import { execFileSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { realpathSync, writeFileSync } from "node:fs";
import { constants, tmpdir } from "node:os";
import { join } from "node:path";
import { typescript } from "./typescript.mjs";
import { clippy, installRust, rustfmt } from "./rust.mjs";

process.chdir(join(import.meta.dirname, "../.."));
function checkout() {
  const state = execFileSync(
    "git",
    ["--no-optional-locks", "status", "--porcelain=v2", "--branch", "--untracked-files=all"],
    { encoding: "utf8", stdio: "pipe" },
  );
  const revision = state.match(/^# branch\.oid ([a-f0-9]{40})\n# branch\.head .+\n/)?.[1];
  if (!revision) throw new Error("Incomplete Git status");
  return { state, revision, dirty: /^[^#]/m.test(state) };
}

// Register checks in order, cheapest first. Each adapter returns fresh, sanitized
// { status, count, findings, unit? } or { status, setup }. Never echo tool output.
const checks = [
  ["TypeScript", typescript, "Install locked dependencies with npm --prefix desktop ci."],
  ["ESLint", eslint, "Restore desktop/eslint.config.mjs and run npm --prefix desktop ci."],
  ["Prettier", prettier, "Install locked dependencies with npm --prefix desktop ci."],
  ["rustfmt", rustfmt, installRust],
  ["Clippy", clippy, installRust],
];
const lines = [];
let passed = 0;
let details = [];
async function run(before) {
  lines.push(`Quality at ${before.revision} (${before.dirty ? "local modifications" : "clean"})`);
  if (
    process.env.GITHUB_ACTIONS === "true" &&
    (before.dirty || before.revision !== process.env.GITHUB_SHA)
  ) {
    lines.push("SETUP Git — check out the clean Actions event revision.");
    return 78;
  }
  if (!checks.length) {
    lines.push("SETUP No checks selected. Restore the check list.");
    return 78;
  }
  for (const [name, check, remedy] of checks) {
    let result;
    try {
      result = await check();
      const { status, count, findings, setup } = result;
      const validStatus = Number.isInteger(status) && status >= 0 && status <= 255;
      const complete = setup
        ? status !== 0
        : Number.isInteger(count) &&
          count > 0 &&
          Array.isArray(findings) &&
          (status === 0) === (findings.length === 0);
      if (!validStatus || !complete) {
        result = {
          status: validStatus && status !== 0 ? status : 78,
          setup: "Incomplete check result. " + remedy,
        };
      }
    } catch {
      result = { status: 78, setup: remedy };
    }
    if (result.setup) {
      lines.push(`SETUP ${name} — ${result.setup}`);
      return result.status;
    }
    const { status, count, findings, unit = "files" } = result;
    if (status) {
      // The Workflow's private evidence expires with the Command. Give the
      // implementer a bounded batch while keeping the local summary short.
      const limit = process.env.AGENT_GRAPH_QUALITY_BATCH === "1" ? 6 : 1;
      lines.push(
        `FAIL ${name} (${count} ${unit}, ${findings.length} finding${findings.length === 1 ? "" : "s"}, exit ${status})`,
        ...findings.slice(0, limit),
      );
      details = findings.slice(limit);
      return status;
    }
    lines.push(`PASS ${name} (${count} ${unit})`);
    passed++;
  }
  return 0;
}
function invalidate(message) {
  lines.splice(0, lines.length, "SETUP Git — " + message);
  details = [];
  passed = 0;
}
try {
  const before = checkout();
  process.exitCode = await run(before);
  if (checkout().state !== before.state) {
    invalidate("The checkout changed during checks. Rerun on a stable revision.");
    process.exitCode ||= 78;
  }
} catch (error) {
  invalidate("Install Git and run from a checkout with a commit.");
  process.exitCode ||= error.signal ? 128 + constants.signals[error.signal] : error.status || 78;
}
lines.push(`${passed}/${checks.length} checks passed`, "Rerun scripts/quality");
try {
  const directory = realpathSync(tmpdir());
  if (
    directory === process.cwd() ||
    directory.startsWith(process.cwd() + "/") ||
    !/^\/[a-zA-Z0-9_./ -]+$/.test(directory)
  ) {
    throw new Error("Unsafe evidence directory");
  }
  const evidence = join(directory, `quality-${randomUUID()}.txt`);
  writeFileSync(evidence, [...lines, ...details].join("\n") + "\n", { flag: "wx", mode: 0o600 });
  lines.push(`Evidence ${evidence}`);
} catch {
  lines.push(
    "SETUP Cannot save evidence. Set TMPDIR to a writable directory outside the checkout.",
  );
  process.exitCode ||= 78;
}
console.log(lines.join("\n"));
