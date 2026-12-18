import assert from "node:assert/strict";
import { cpSync, readFileSync, rmSync } from "node:fs";
import test from "node:test";

export function desktopChecks(project) {
  function compare({ git, run }, status) {
    git("add", ".");
    git(
      "-c",
      "user.name=Test",
      "-c",
      "user.email=test@example.org",
      "commit",
      "-qm",
      "fixture",
    );
    const local = run();
    assert.equal(local.status, status, local.output);
    const actions = run({
      GITHUB_ACTIONS: "true",
      GITHUB_SHA: git("rev-parse", "HEAD"),
    });
    assert.equal(actions.status, status, actions.output);
    assert.equal(actions.report, local.report);
    assert.equal(git("status", "--porcelain"), "");
    return local;
  }

  function check(name, rule, remedy, bad, good) {
    test(name, (t) => {
      const fixture = project(t);
      const file = "desktop/src/Example.tsx";
      function example(source, status) {
        fixture.write(file, source);
        const { output } = compare(fixture, status);
        assert.equal(readFileSync(fixture.path(file), "utf8"), source);
        return output;
      }
      const failure = example(bad, 1);
      assert.match(failure, /PASS TypeScript/);
      assert.match(failure, /desktop\/src\/Example\.tsx:\d+:\d+/);
      assert.ok(failure.includes(rule), failure);
      assert.match(failure, remedy);
      assert.match(example(good, 0), /PASS ESLint/);
    });
  }

  test("desktop operations go through the shared client locally and on Actions", (t) => {
    const fixture = project(t);
    const { path, write } = fixture;
    for (const file of [
      "desktop/src",
      "desktop/test/runs.ts",
      "local-api/notifications.json",
      "service/src/run/review.contract.json",
      "service/tests/fixtures/legacy-runs.json",
    ]) {
      cpSync(file, path(file), { recursive: true });
    }
    const bypasses = {
      "Direct.tsx":
        'import { invoke } from "@tauri-apps/api/core";\nexport const pause = () => invoke("act", { operation: { op: "pause", id: 7 } });',
      "Alias.ts":
        'import { invoke as send } from "@tauri-apps/api/core";\nexport const watch = () => send("watch");',
      "editor/helper.ts":
        'import * as native from "@tauri-apps/api";\nexport const pause = (id: number) => native.core.invoke("act", { operation: { op: "pause", id } });',
      "editor/barrel.ts":
        'export { invoke as send } from "@tauri-apps/api/core";',
      "editor/lazy.ts":
        'export const pause = async () => (await import("@tauri-apps/api/core")).invoke("act", { operation: { op: "pause", id: 7 } });',
      "editor/template.ts":
        "export const load = () => import(`@tauri-apps/api/core`);",
      "editor/mock.ts":
        'import { mockIPC } from "@tauri-apps/api/mocks";\nmockIPC(() => ({ runs: [] }));',
      "editor/helper.cjs":
        'module.exports = require("@tauri-apps/api/core").invoke;',
      "editor/template-global.js":
        "export const send = window[`__TAURI_INTERNALS__`].invoke;",
      "editor/global.js":
        "export const send = window.__TAURI_INTERNALS__.invoke;",
    };
    write(
      "desktop/src/Caller.tsx",
      `import { pause } from "./editor/helper";

export const pauseSelected = () => pause(7);
`,
    );
    for (const [file, source] of Object.entries(bypasses))
      write("desktop/src/" + file, source + "\n");
    const failure = compare(fixture, 1);
    assert.match(failure.output, /PASS TypeScript/);
    assert.match(failure.output, /FAIL ESLint/);
    assert.match(failure.output, /invokeOperation.*service/);
    for (const file of Object.keys(bypasses)) {
      const finding = failure.report
        .split("\n")
        .find((line) => line.includes("desktop/src/" + file + ":"));
      assert.match(
        finding ?? "",
        /no-restricted-.*invokeOperation.*service/,
        file,
      );
    }
    for (const file of Object.keys(bypasses))
      rmSync(path("desktop/src/" + file));
    write(
      "desktop/src/editor/helper.ts",
      `import { invokeOperation as send } from "../service";

export const pause = (id: number) => send({ op: "pause", id });
`,
    );
    assert.match(compare(fixture, 0).output, /PASS ESLint/);
  });

  const component = `import { useState } from "react";

export function Example({ enabled }: { enabled: boolean }) {
`;
  check(
    "conditional Hook breaks rendering order",
    "react-hooks/rules-of-hooks",
    /unconditionally/,
    component +
      "  if (!enabled) return null;\n  const [value] = useState(1);\n  return value;\n}\n",
    component +
      "  const [value] = useState(1);\n  return enabled ? value : null;\n}\n",
  );
  check(
    "unused TypeScript variable",
    "@typescript-eslint/no-unused-vars",
    /remove/i,
    "const unused: number = 1;\nexport const value = 2;\n",
    "export const value = 2;\n",
  );
  check(
    "explicit any defeats type checking",
    "@typescript-eslint/no-explicit-any",
    /unknown/,
    "export function stringify(value: any) {\n  return String(value);\n}\n",
    "export function stringify(value: unknown) {\n  return String(value);\n}\n",
  );
  const effect = `import { useEffect } from "react";

export function Example({ title }: { title: string }) {
  useEffect(() => {
    document.title = title;
`;
  check(
    "missing dependency leaves stale effects",
    "react-hooks/exhaustive-deps",
    /dependenc/,
    effect + "  }, []);\n  return null;\n}\n",
    effect + "  }, [title]);\n  return null;\n}\n",
  );
  check(
    "formatting drift is reported without fixing the file",
    "Prettier",
    /format/i,
    "export const title='Desktop';\n",
    'export const title = "Desktop";\n',
  );

  test("Prettier syntax errors keep exit 2 without exposing file content or unsafe paths", (t) => {
    const { path, run, write } = project(t);
    const file = "desktop/src/unsafe\n::error::private-token.css";
    const bad = ".private-token { color: red;\n";
    write(file, bad);
    const result = run();
    assert.equal(result.status, 2, result.output);
    assert.match(result.output, /FAIL Prettier/);
    assert.match(result.report, /\[source\]:1:1 Prettier.*syntax/);
    assert.doesNotMatch(
      result.report + result.output,
      /private-token|::error::/,
    );
    assert.equal(readFileSync(path(file), "utf8"), bad);
    write(file, ".private-token {\n  color: red;\n}\n");
    assert.equal(run().status, 0);
  });
}
