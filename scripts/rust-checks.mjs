import assert from "node:assert/strict";
import { chmodSync, cpSync, existsSync, mkdirSync, readFileSync, symlinkSync } from "node:fs";
import { resolve } from "node:path";
import test from "node:test";

export function rustChecks(project) {
  // Replace the tiny fixture with the real Rust workspace and its locked lint policy.
  function workspace(t) {
    const { git, path, write, run } = project(t);
    for (const file of [
      ".gitignore",
      ".agent-graph",
      "Cargo.toml",
      "Cargo.lock",
      "workflow.schema.json",
      "examples",
      "local-api",
      "service",
      "desktop/src-tauri",
    ]) {
      cpSync(file, path(file), {
        recursive: true,
        filter: (src) => src !== "desktop/src-tauri/gen",
      });
    }
    return {
      path,
      commit(file, code) {
        write(file, code);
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
      },
      run(status, expected) {
        const result = run({
          CARGO_TARGET_DIR: resolve("target/quality"),
          GITHUB_ACTIONS: process.env.GITHUB_ACTIONS || "",
          GITHUB_SHA: git("rev-parse", "HEAD"),
        });
        assert.equal(result.status, status, result.output);
        assert.match(result.output, expected);
        assert.match(result.report, expected);
        assert.equal(git("status", "--porcelain"), "");
        assert.ok(!existsSync(path("desktop/dist")));
        assert.ok(!existsSync(path("desktop/src-tauri/gen")));
      },
    };
  }

  test("an interrupted or incomplete Cargo report cannot reuse earlier evidence", (t) => {
    const { write, path, run } = project(t);
    const previous = run();
    assert.equal(previous.status, 0, previous.output);
    const env = { PATH: path("") + ":" + process.env.PATH };
    for (const [command, status] of [
      ["kill -TERM $$", 143],
      ["echo synthetic_private_value; exit 37", 37],
      ["exit 0", 78],
    ]) {
      write(
        "cargo",
        `#!/bin/sh
if [ "$1" = clippy ] && [ "$2" != --version ]; then
  ${command}
fi
PATH="\${PATH#*:}" exec cargo "$@"
`,
      );
      chmodSync(path("cargo"), 0o700);
      const result = run(env);
      assert.equal(result.status, status, result.output);
      assert.match(result.output, /SETUP Clippy/);
      assert.doesNotMatch(result.report, /PASS Clippy|synthetic_private_value/);
    }
  });

  test("Clippy reports violations through a symlinked Cargo target", (t) => {
    const { path, run, write } = project(t);
    mkdirSync(path("target"));
    symlinkSync(path("target"), path("linked"));
    const env = { CARGO_TARGET_DIR: path("linked/cache") };
    write("local-api/src/lib.rs", "pub fn check(ok: bool) {\n    assert_eq!(ok, true);\n}\n");
    const result = run(env);
    assert.equal(result.status, 101, result.output);
    assert.match(result.report, /FAIL Clippy/);
    assert.match(result.output, /local-api\/src\/lib.rs:2:5 clippy::bool_assert_comparison/);
    write("local-api/src/lib.rs", "pub fn check(ok: bool) {\n    assert!(ok);\n}\n");
    assert.equal(run(env).status, 0);
  });

  test("Rust syntax errors return a source location without exposing code", (t) => {
    const { write, run } = project(t);
    write("local-api/src/lib.rs", "pub fn synthetic_private_value(\n");
    const result = run();
    assert.equal(result.status, 1);
    assert.match(result.output, /FAIL rustfmt/);
    assert.match(result.output, /local-api\/src\/lib.rs:1:\d+ .*syntax/);
    assert.doesNotMatch(result.report, /synthetic_private_value/);
  });

  test("rustfmt catches drift in an included desktop file and accepts its correction", (t) => {
    const { path, commit, run } = workspace(t);
    const file = "desktop/src-tauri/src/app.rs";
    const good = readFileSync(path(file), "utf8");
    commit(file, good.replace("fn launch()", "fn   launch()"));
    run(1, /desktop\/src-tauri\/src\/app.rs:\d+ rustfmt/);
    commit(file, good);
    run(0, /PASS rustfmt \(\d+ files\)/);
  });

  test("Clippy denies warnings in workspace test targets and accepts a correction", (t) => {
    const { path, commit, run } = workspace(t);
    const file = "local-api/tests/fixture.rs";
    const good = "#[test]\nfn check() {\n    let ready = true;\n    assert!(ready);\n}\n";
    commit(file, good.replace("assert!(ready)", "assert_eq!(ready, true)"));
    run(101, /local-api\/tests\/fixture.rs:4:\d+ clippy::bool_assert_comparison/);
    commit(file, good);
    run(0, /PASS Clippy \(\d+ targets\)/);
  });

  function sharedApi(t) {
    const { path, commit, run } = workspace(t);
    const file = "local-api/src/lib.rs";
    const original = readFileSync(path(file), "utf8");
    // Keep the test module last so Clippy only sees the intended violation.
    const tests = original.indexOf("\n#[cfg(test)]");
    const at = tests === -1 ? original.length : tests;
    return {
      run,
      commitFunction(code) {
        commit(file, original.slice(0, at) + "\n" + code + original.slice(at));
      },
    };
  }

  test("unsafe shared API code requires a safe operation", (t) => {
    const { commitFunction, run } = sharedApi(t);
    commitFunction(
      "pub fn first(values: &[u8]) -> u8 {\n    unsafe { *values.get_unchecked(0) }\n}\n",
    );
    run(101, /local-api\/src\/lib.rs:\d+:\d+ unsafe_code .*safe operation/);
    commitFunction("pub fn first(values: &[u8]) -> Option<&u8> {\n    values.first()\n}\n");
    run(0, /PASS Clippy/);
  });

  test("unchecked shared API unwrap requires explicit error handling", (t) => {
    const { commitFunction, run } = sharedApi(t);
    commitFunction("pub fn parse(value: &str) -> u8 {\n    value.parse().unwrap()\n}\n");
    run(101, /local-api\/src\/lib.rs:\d+:\d+ clippy::unwrap_used .*propagate/);
    commitFunction("pub fn parse(value: &str) -> Result<u8> {\n    Ok(value.parse()?)\n}\n");
    run(0, /PASS Clippy/);
  });
}
