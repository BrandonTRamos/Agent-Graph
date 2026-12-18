import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

export function desktopChecks(project) {
  function check(name, rule, remedy, bad, good) {
    test(name, (t) => {
      const { git, path, write, run } = project(t);
      const file = "desktop/src/Example.tsx";
      function compare(source, status) {
        write(file, source);
        git("add", file);
        git(
          "-c",
          "user.name=Test",
          "-c",
          "user.email=test@example.org",
          "commit",
          "-qm",
          name,
        );
        const local = run();
        assert.equal(local.status, status, local.output);
        const actions = run({
          GITHUB_ACTIONS: "true",
          GITHUB_SHA: git("rev-parse", "HEAD"),
        });
        assert.equal(actions.status, status, actions.output);
        assert.equal(actions.report, local.report);
        assert.equal(readFileSync(path(file), "utf8"), source);
        assert.equal(git("status", "--porcelain"), "");
        return local.output;
      }
      const failure = compare(bad, 1);
      assert.match(failure, /PASS TypeScript/);
      assert.match(failure, /desktop\/src\/Example\.tsx:\d+:\d+/);
      assert.ok(failure.includes(rule), failure);
      assert.match(failure, remedy);
      assert.match(compare(good, 0), /PASS ESLint/);
    });
  }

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
