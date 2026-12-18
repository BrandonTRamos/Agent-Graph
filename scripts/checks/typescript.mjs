import { desktopFiles, sourcePath, verifyVersion } from "./inputs.mjs";
import { relative } from "node:path";

export async function typescript() {
  const { default: ts } = await import("../../desktop/node_modules/typescript/lib/typescript.js");
  verifyVersion("typescript", ts.version);
  const selected = new Set(desktopFiles());
  const config = ts.getParsedCommandLineOfConfigFile(
    "desktop/tsconfig.json",
    {
      strict: true,
      noEmit: true,
      noCheck: false,
      listFilesOnly: false,
      traceResolution: false,
    },
    {
      ...ts.sys,
      onUnRecoverableConfigFileDiagnostic() {},
      // Filter discovery only. Explicit inputs and imports still need to resolve.
      readDirectory(...args) {
        return ts.sys.readDirectory(...args).filter((file) => {
          const path = relative(process.cwd(), file);
          return !/^desktop\/(src|test)\//.test(path) || selected.has(path);
        });
      },
    },
  );
  if (!config) return { status: 78, setup: "Restore a readable desktop/tsconfig.json." };
  const program = ts.createProgram({
    ...config,
    rootNames: config.fileNames,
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
      location = `${sourcePath(path)}:${line + 1}:${character + 1}`;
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
