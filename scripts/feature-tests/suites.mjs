import { execFileSync } from "node:child_process";
import { join } from "node:path";

import { rustSuites } from "./rust.mjs";
let rust;
const here = import.meta.dirname;
export function git(...args) {
  return execFileSync("git", ["--no-optional-locks", ...args], {
    encoding: "utf8",
    stdio: "pipe",
    timeout: 10000,
    killSignal: "SIGKILL",
  });
}

export async function nodeSuite(files, command) {
  const shards = [];
  for (const file of files) {
    const names = JSON.parse(
      await command([process.execPath, join(here, "node-list.mjs"), file]),
    );
    const id = (name) => file + "#" + name;
    shards.push({
      ids: names.map(id),
      async run() {
        const output = await command(
          [
            process.execPath,
            "--test",
            "--test-reporter=" + join(here, "node-report.mjs"),
            file,
          ],
          [0, 1],
        );
        const { rows, counts, summary, signal, exit } = JSON.parse(output);
        if (signal || exit) throw Object.assign(Error(), { signal, exit });
        if (!summary) throw Error();
        for (const total of [counts, summary]) {
          if (
            total.tests !== rows.length ||
            total.cancelled ||
            total.passed !==
              rows.filter(([, status]) => status === "passed").length ||
            total.failed !==
              rows.filter(([, status]) => status === "failed").length ||
            total.skipped + total.todo !==
              rows.filter(([, status]) => status === "skipped").length
          )
            throw Error();
        }
        return rows.map(([name, status]) => [id(name), status]);
      },
    });
  }
  return shards;
}

// These are stateful journeys. A failure ends the journey, so inventory one
// composite case per process and require its ordered checkpoints on success.
export const checkpoints = {
  installed: [
    "production",
    "ready",
    "keyboard",
    "save",
    "reopen",
    "reconnect",
    "gate",
    "conflict",
    "connect",
    "correction",
    "mcp",
    "disconnected",
    "watch",
    "replay",
    "layout",
    "notifications",
    "review",
  ],
  canvas: ["preview", "edit", "connect", "narrow"],
};

const programs = {
  installed: [["sh", "scripts/smoke.sh"], "Installed desktop smoke passed"],
  canvas: [
    [process.execPath, "scripts/canvas_interactions.mjs"],
    "Canvas interactions passed",
  ],
};
export const groups = {
  delivery: 120,
  desktop: 120,
  python: 60,
  quality: 900,
  api: 900,
  service: 1200,
  decisions: 1200,
  fuzz: 1200,
  stress: 900,
  sdk: 3600,
  canvas: 300,
  installed: 900,
  visual: 180,
  benchmark: 300,
};
export async function discover(group, command, head) {
  if (group === "visual") return (await import("./visual.mjs")).visualSuite();
  if (group === "stress")
    return (await import("./stress.mjs")).stressSuites(head);
  if (group === "decisions")
    return (await import("./decisions.mjs")).decisionSuites();
  if (group === "fuzz") {
    const { fuzzSuites } = await import("../fuzz/suite.mjs");
    return fuzzSuites(head);
  }
  if (group === "benchmark") {
    const { benchmark } = await import("./benchmark.mjs");
    git("ls-files", "--error-unmatch", "--", "scripts/benchmark.py", "scripts/smoke.sh");
    return [benchmark];
  }
  if (Object.hasOwn(programs, group)) {
    const [argv, marker] = programs[group];
    const steps = checkpoints[group];
    const id = argv.slice(1).join(" ") + "#" + steps.join("+");
    if (!git("ls-files", "--error-unmatch", "--", argv[1])) throw Error();
    return [
      {
        ids: [id],
        async run() {
          const output = await command(argv, [0, 1]);
          const lines = output.trimEnd().split("\n");
          const end = lines.pop();
          if (lines.includes(marker)) throw Error();
          const seen = lines.filter((line) => line.startsWith("Journey "));
          if (
            seen.some(
              (line, i) =>
                i >= steps.length || line !== "Journey " + steps[i],
            )
          )
            throw Error();
          if (
            end === "Journey assertion failed" &&
            seen.length >= (group === "installed" ? 2 : 1)
          ) {
            this.interaction = steps[seen.length] ?? "teardown";
            return [[id, "failed"]];
          }
          if (seen.length !== steps.length || end !== marker) {
            const location = group === "installed" &&
              /^Incomplete ((?:mcp_smoke|github_steps|typescript_steps|command_steps|desktop_driver|workflow_editor|composition|editor_journey|monitor|replay)\.py:[1-9]\d{0,3})$/.exec(end);
            throw Object.assign(Error(), {
              incomplete: steps[seen.length] ?? "teardown",
              location: location?.[1],
            });
          }
          return [[id, "passed"]];
        },
      },
    ];
  }
  if (["api", "service", "sdk"].includes(group)) {
    rust ??= await rustSuites(command);
    return rust[group];
  }
  if (group === "python") {
    const runner = ["python3", "-B", join(here, "unittest-runner.py")];
    return [
      {
        ids: JSON.parse(await command([...runner, "list"])),
        run: async () => JSON.parse(await command([...runner, "run"], [0, 1])),
      },
    ];
  }
  const files = git("ls-files", "-z")
    .split("\0")
    .filter((f) => /\.(?:test|spec)\.[cm]?[jt]s$/.test(f));
  const assigned = (file) =>
    file.startsWith("desktop/")
      ? "desktop"
      : file === "scripts/quality.test.mjs"
        ? "quality"
        : "delivery";
  return nodeSuite(
    files.filter((f) => assigned(f) === group),
    command,
  );
}
