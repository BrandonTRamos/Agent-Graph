import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync } from "node:fs";
import { sourcePath, trackedAndNew } from "./inputs.mjs";
import { constants } from "node:os";
import { dirname, join, relative, resolve } from "node:path";

export const installRust = "Install Rust 1.100.1 with rustfmt and Clippy.";

function invoke(command, args, options = {}) {
  const result = spawnSync(command, args, { encoding: "utf8", maxBuffer: 16 << 20, ...options });
  const status = result.signal ? 128 + constants.signals[result.signal] : result.status;
  if (result.signal) return { status, setup: "Tool interrupted. Rerun on a stable Host." };
  if (result.error) return { status: status || 78, setup: installRust };
  return { status, stdout: result.stdout, stderr: result.stderr };
}

function sources(patterns) {
  return trackedAndNew(patterns).filter(existsSync);
}

export function rustfmt() {
  const version = invoke("rustfmt", ["--version"]);
  if (version.status || !version.stdout.startsWith("rustfmt 1.11.0-stable (20ddd01716 ")) {
    return { status: version.status || 78, setup: installRust };
  }
  // All crates use edition 2024. Enumerate files once, including include! sources
  // such as desktop/src-tauri/src/app.rs that cargo fmt misses.
  const files = sources(["*.rs"]);
  if (!files.length) return { status: 78, setup: "Restore the workspace Rust sources." };
  const result = invoke("rustfmt", [
    "--check",
    "--verbose",
    "--color",
    "never",
    "--edition",
    "2024",
    "--config",
    "skip_children=true",
    ...files.map((file) => resolve(file)),
  ]);
  if (result.setup) return result;
  const formatted = new Set();
  const findings = [];
  for (const line of result.stdout.split("\n")) {
    if (line.startsWith("Formatting ")) formatted.add(relative(process.cwd(), line.slice(11)));
    const match = line.match(/^Diff in (.+):(\d+):$/);
    if (match) {
      const file = relative(process.cwd(), match[1]);
      findings.push(
        `${sourcePath(file)}:${match[2]} rustfmt — Format the file with rustfmt --edition 2024.`,
      );
    }
  }
  for (const [, name, line, column] of result.stderr.matchAll(/^ +--> (.+):(\d+):(\d+)$/gm)) {
    const file = relative(process.cwd(), name);
    if (files.includes(file))
      findings.push(
        `${sourcePath(file)}:${line}:${column} rustfmt — Fix Rust syntax before formatting.`,
      );
  }
  if (!result.status && files.some((file) => !formatted.has(file))) {
    return { status: result.status || 78, setup: "Check Rust syntax and rustfmt installation." };
  }
  return { status: result.status, count: files.length, findings };
}

const setup =
  "Check Cargo.lock, fetch locked dependencies and install Linux native development packages (docs/quality.md).";

const remedies = new Map([
  ["unsafe_code", "Use a safe operation such as slice.get(index)."],
  ["clippy::unwrap_used", "Return a Result and propagate errors with ? or handle None explicitly."],
  ["clippy::bool_assert_comparison", "Use assert! with the condition."],
]);

export function clippy() {
  for (const [command, args, prefix] of [
    ["rustc", ["--version"], "rustc 1.100.1 "],
    ["cargo", ["--version"], "cargo 1.100.1 "],
    ["cargo", ["clippy", "--version"], "clippy 0.1.100 (20ddd01716 "],
  ]) {
    const version = invoke(command, args);
    if (version.status || !version.stdout.startsWith(prefix)) {
      return { status: version.status || 78, setup: installRust };
    }
  }
  // Tauri writes gen/schemas and embeds dist. Give it a private source tree
  // and empty assets. The separate desktop build still bundles the real UI.
  // Only the Workflow Command opts into a fingerprinted cache in the sandbox.
  // Agent prechecks keep Cargo inside the same private tree as the source copy.
  const sandbox = process.cwd() === "/workspace" && process.env.HOME === "/tmp";
  const ephemeral = sandbox && !process.env.CARGO_TARGET_DIR;
  const cache = resolve(process.env.CARGO_TARGET_DIR || (ephemeral ? "target" : "target/quality"));
  mkdirSync(cache, { recursive: true });
  const parent = realpathSync(cache);
  if (sandbox && parent !== cache) return { status: 78, setup: "Use a real Cargo target directory." };
  const cwd = mkdtempSync(join(parent, "sources-"));
  const target = ephemeral ? join(cwd, "target") : parent;
  try {
    for (const file of sources([
      "Cargo.*",
      "workflow.schema.json",
      ".agent-graph",
      "examples",
      "desktop/src-tauri",
      "local-api",
      "service",
    ])) {
      const dest = join(cwd, file);
      mkdirSync(dirname(dest), { recursive: true });
      copyFileSync(file, dest);
    }
    mkdirSync(join(cwd, "desktop/dist"), { recursive: true });
    const options = { cwd, env: { ...process.env, TMPDIR: cwd, CARGO_TARGET_DIR: target } };
    const metadata = invoke(
      "cargo",
      ["metadata", "--offline", "--locked", "--no-deps", "--format-version=1"],
      options,
    );
    if (metadata.status) return { status: metadata.status, setup: metadata.setup || setup };
    const targets = new Set(
      JSON.parse(metadata.stdout).packages.flatMap((pkg) =>
        pkg.targets.map((target) => target.src_path),
      ),
    );
    const result = invoke(
      "cargo",
      [
        "clippy",
        "--offline",
        "--locked",
        "--workspace",
        "--all-targets",
        "--all-features",
        "--message-format=json",
        "--",
        "-D",
        "warnings",
      ],
      options,
    );
    if (result.setup) return result;
    try {
      return report(result, cwd, targets);
    } catch {
      return { status: result.status || 78, setup: "Incomplete Cargo output. " + setup };
    }
  } finally {
    rmSync(cwd, { recursive: true, force: true });
  }
}

function report(result, cwd, targets) {
  const count = targets.size;
  const findings = new Set();
  const records = result.stdout
    .trim()
    .split("\n")
    .filter(Boolean)
    .map((line) => JSON.parse(line));
  for (const record of records) {
    if (record.reason === "compiler-artifact") targets.delete(record.target.src_path);
    if (record.reason !== "compiler-message" || record.message.level !== "error") continue;
    const span = record.message.spans.find((s) => s.is_primary);
    if (!span || !record.target.src_path.startsWith(cwd + "/")) continue;
    const code = record.message.code?.code || "rustc";
    const rule = /^(clippy::)?[a-zA-Z0-9_]+$/.test(code) ? code : "rustc";
    const remedy =
      remedies.get(rule) ??
      "Inspect the diagnostic with cargo clippy --locked --workspace --all-targets --all-features -- -D warnings.";
    findings.add(
      `${sourcePath(span.file_name)}:${span.line_start}:${span.column_start} ${rule} — ${remedy}`,
    );
  }
  const last = records.at(-1);
  if (
    last?.reason !== "build-finished" ||
    last.success !== (result.status === 0) ||
    (result.status ? !findings.size : targets.size)
  ) {
    return { status: result.status || 78, setup };
  }
  return { status: result.status, count, unit: "targets", findings: [...findings] };
}
