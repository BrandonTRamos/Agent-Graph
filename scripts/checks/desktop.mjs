import { readFileSync, readdirSync, existsSync } from "node:fs";
import { createRequire } from "node:module";
import { resolve } from "node:path";

const require = createRequire(
  new URL("../../desktop/package.json", import.meta.url),
);
function verify(...packages) {
  const lock = require("./package-lock.json");
  for (const name of packages) {
    if (
      require(name + "/package.json").version !==
      lock.packages["node_modules/" + name].version
    ) {
      throw new Error("Desktop tool version mismatch");
    }
  }
}

function files() {
  return ["src", "test"]
    .filter((dir) => existsSync("desktop/" + dir))
    .flatMap((dir) =>
      readdirSync("desktop/" + dir, { recursive: true }).map(
        (name) => dir + "/" + name,
      ),
    )
    .filter((name) => /\.(?:[mc]?[jt]s|[jt]sx)$/.test(name))
    .sort();
}

function location(path, line, column) {
  const safe = /^[a-zA-Z0-9_./-]{1,192}$/.test(path);
  return `${safe ? "desktop/" + path : "[source]"}:${line}:${column}`;
}

const remedies = {
  "react-hooks/rules-of-hooks":
    "Call Hooks unconditionally before early returns.",
  "react-hooks/exhaustive-deps":
    "Include reactive dependencies or separate non-reactive logic with useEffectEvent.",
  "@typescript-eslint/no-unused-vars": "Use or remove the unused binding.",
  "@typescript-eslint/no-explicit-any":
    "Declare a concrete type or narrow unknown before use.",
};

export async function eslint() {
  verify("eslint", "typescript-eslint", "eslint-plugin-react-hooks");
  const { ESLint } = require("eslint");
  const lint = new ESLint({ cwd: resolve("desktop"), globInputPaths: false });
  const sources = files();
  const findings = [];
  for (const path of sources) {
    const [result] = await lint.lintText(
      readFileSync("desktop/" + path, "utf8"),
      { filePath: path },
    );
    if (!result) throw new Error("Missing lint result");
    for (const { line, column, ruleId } of result.messages) {
      const rule = Object.hasOwn(remedies, ruleId) ? ruleId : "ESLint";
      const remedy =
        remedies[rule] ?? "Inspect the source and lint directives with ESLint.";
      findings.push(`${location(path, line, column)} ${rule} — ${remedy}`);
    }
  }
  return { status: findings.length ? 1 : 0, count: sources.length, findings };
}
