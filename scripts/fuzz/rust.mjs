import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

export async function build(command) {
  const log = await command([
    "cargo",
    "test",
    "-p",
    "agent-graph-service",
    "--bin",
    "agent-graph-service",
    "--offline",
    "--locked",
    "--all-features",
    "--no-run",
    "--message-format=json",
  ]);
  const events = log
    .trim()
    .split("\n")
    .map((line) => JSON.parse(line));
  const binaries = events.filter(
    (e) =>
      e.target?.name === "agent-graph-service" &&
      e.profile?.test &&
      e.executable,
  );
  if (!events.at(-1)?.success || binaries.length !== 1) throw Error("build");
  return binaries[0].executable;
}

export function observe(binary, test) {
  const dir = mkdtempSync(join(tmpdir(), "fuzz-"));
  try {
    const child = spawnSync(
      binary,
      ["--exact", "fuzz::observe", "--nocapture"],
      {
        encoding: "utf8",
        input: JSON.stringify(test),
        cwd: dir,
        maxBuffer: 2 << 20,
        timeout: 3000,
        killSignal: "SIGKILL",
        env: {
          HOME: dir,
          TMPDIR: dir,
          XDG_STATE_HOME: dir,
          XDG_CONFIG_HOME: dir,
          AG_FUZZ: "1",
          AGENT_GRAPH_TEST_NOW_MS: "1000",
        },
      },
    );
    const lines = child.stdout?.match(/^OBSERVED (.+)$/gm);
    if (
      child.status !== 0 ||
      child.error ||
      lines?.length !== 1 ||
      !child.stdout.includes("test result: ok. 1 passed; 0 failed; 0 ignored;")
    )
      throw Error("incomplete Rust observation");
    return JSON.parse(lines[0].slice(9));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}
