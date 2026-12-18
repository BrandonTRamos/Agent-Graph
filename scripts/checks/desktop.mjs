import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { desktopFiles, desktopRequire as require, sourcePath, verifyVersion } from "./inputs.mjs";

function verify(...packages) {
  for (const name of packages) verifyVersion(name, require(name + "/package.json").version);
}

function files(format = false) {
  return desktopFiles()
    .map((path) => path.slice("desktop/".length))
    .filter((path) => {
      if (/^(src|test)\//.test(path)) {
        return (
          /\.(?:[mc]?[jt]s|[jt]sx)$/.test(path) ||
          (format && (/\.(?:css|html)$/.test(path) || /^src\/.*\.json$/s.test(path)))
        );
      }
      return (
        format &&
        !path.includes("/") &&
        /(?:\.html|^eslint\.config\.mjs|^tsconfig\.json|^package\.json)$/.test(path)
      );
    })
    .sort();
}

function location(path, line, column) {
  return `${sourcePath("desktop/" + path)}:${line}:${column}`;
}

const client = "Use invokeOperation or useService from desktop/src/service.ts.";
const remedies = {
  "no-restricted-imports": client,
  "no-restricted-syntax": client,
  "react-hooks/rules-of-hooks": "Call Hooks unconditionally before early returns.",
  "react-hooks/exhaustive-deps":
    "Include reactive dependencies or separate non-reactive logic with useEffectEvent.",
  "@typescript-eslint/no-unused-vars": "Use or remove the unused binding.",
  "@typescript-eslint/no-explicit-any": "Declare a concrete type or narrow unknown before use.",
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
    const [result] = await lint.lintText(readFileSync("desktop/" + path, "utf8"), {
      filePath: path,
    });
    if (!result) throw new Error("Missing lint result");
    for (const { line, column, ruleId } of result.messages) {
      const rule = Object.hasOwn(remedies, ruleId) ? ruleId : "ESLint";
      const remedy = remedies[rule] ?? "Inspect the source and lint directives with ESLint.";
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
