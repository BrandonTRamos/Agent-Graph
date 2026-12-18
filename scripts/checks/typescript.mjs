import { sources as inputs } from "./inputs.mjs";
import { relative } from "node:path";
import { readFileSync } from "node:fs";

export async function typescript() {
  const { default: ts } = await import("../../desktop/node_modules/typescript/lib/typescript.js");
  const lock = JSON.parse(readFileSync("desktop/package-lock.json", "utf8"));
  if (ts.version !== lock.packages["node_modules/typescript"].version) {
    throw new Error("TypeScript version mismatch");
  }
  const config = ts.getParsedCommandLineOfConfigFile(
    "desktop/tsconfig.json",
    {
      strict: true,
      noEmit: true,
      noCheck: false,
      listFilesOnly: false,
      traceResolution: false,
    },
    { ...ts.sys, onUnRecoverableConfigFileDiagnostic() {} },
  );
  if (!config) return { status: 78, setup: "Restore a readable desktop/tsconfig.json." };
  const selected = new Set(inputs(["desktop/src", "desktop/test"]));
  // Only narrow discovery. Imported dependencies still participate in type checking.
  const rootNames = config.fileNames.filter((file) => {
    const path = relative(process.cwd(), file);
    return !/^desktop\/(src|test)\//.test(path) || selected.has(path);
  });
  const program = ts.createProgram({
    ...config,
    rootNames,
    configFileParsingDiagnostics: config.errors,
  });
  const sources = [...selected].filter(
    (file) => /^desktop\/src\/.*\.(?:[cm]?ts|tsx)$/s.test(file) && !/\.d\.[cm]?ts$/.test(file),
  );
  if (!sources.length || sources.some((path) => !program.getSourceFile(path))) {
    return {
      status: 78,
      setup: "Select all TypeScript sources in desktop/src via desktop/tsconfig.json.",
    };
  }
  // Use the locked compiler's own CLI status calculation, including noEmit.
  // Never print raw diagnostic text or allow build-info writes.
  const diagnostics = [];
  const status = ts.emitFilesAndReportErrorsAndGetExitStatus(
    program,
    (diagnostic) => diagnostics.push(diagnostic),
    undefined,
    undefined,
    () => {},
  );
  const findings = diagnostics.map(({ file, start, code }) => {
    let location = "desktop/tsconfig.json";
    if (file && start !== undefined) {
      const { line, character } = file.getLineAndCharacterOfPosition(start);
      const path = relative(process.cwd(), file.fileName);
      const safe = /^[a-zA-Z0-9_./-]{1,200}$/.test(path) && !path.startsWith("../");
      location = `${safe ? path : "[source]"}:${line + 1}:${character + 1}`;
    }
    const remedy =
      code === 2322
        ? "Match the value to its declared type."
        : "Run desktop/node_modules/.bin/tsc -p desktop --noEmit locally to inspect the type error.";
    return `${location} TS${code} — ${remedy}`;
  });
  return {
    status,
    count: sources.length,
    findings,
  };
}
