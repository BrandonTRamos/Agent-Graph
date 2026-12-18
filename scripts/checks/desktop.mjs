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

function files(format = false) {
  const paths = ["src", "test"]
    .filter((dir) => existsSync("desktop/" + dir))
    .flatMap((dir) =>
      readdirSync("desktop/" + dir, { recursive: true }).map(
        (name) => dir + "/" + name,
      ),
    )
    .filter(
      (name) =>
        /\.(?:[mc]?[jt]s|[jt]sx)$/.test(name) ||
        (format &&
          (/\.(?:css|html)$/.test(name) || /^src\/.*\.json$/.test(name))),
    );
  if (format)
    paths.push(
      ...readdirSync("desktop").filter((name) =>
        /(?:\.html|^eslint\.config\.mjs|^tsconfig\.json|^package\.json)$/.test(
          name,
        ),
      ),
    );
  return paths.sort();
}

function location(path, line, column) {
  const safe = /^[a-zA-Z0-9_./-]{1,192}$/.test(path);
  return `${safe ? "desktop/" + path : "[source]"}:${line}:${column}`;
}

const client = "Use invokeOperation or useService from desktop/src/service.ts.";
const remedies = {
  "no-restricted-imports": client,
  "no-restricted-syntax": client,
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
  const lint = new ESLint({
    cwd: resolve("desktop"),
    overrideConfigFile: resolve("desktop/eslint.config.mjs"),
  });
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

export async function prettier() {
  verify("prettier");
  const { format } = require("prettier");
  const sources = files(true);
  let status = 0;
  const findings = [];
  for (const path of sources) {
    const source = readFileSync("desktop/" + path, "utf8");
    let formatted;
    try {
      formatted = await format(source, { filepath: path });
    } catch (error) {
      const start = error.loc?.start;
      if (!start) throw error;
      status = 2;
      findings.push(
        `${location(path, start.line, start.column)} Prettier — Fix the syntax before formatting.`,
      );
      continue;
    }
    if (formatted === source) continue;
    status ||= 1;
    let offset = 0;
    while (source[offset] === formatted[offset]) offset++;
    const lines = source.slice(0, offset).split("\n");
    const where = location(path, lines.length, lines.at(-1).length + 1);
    findings.push(
      `${where} Prettier — Format this file with desktop/node_modules/.bin/prettier --write <file> and review the diff.`,
    );
  }
  return { status, count: sources.length, findings };
}
