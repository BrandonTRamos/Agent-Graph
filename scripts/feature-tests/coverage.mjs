import assert from "node:assert/strict";
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join, relative } from "node:path";
import ts from "../../desktop/node_modules/typescript/lib/typescript.js";
import { git, nodeSuite } from "./suites.mjs";

// Count source statement starts before either Node strips types or Vite
// transforms JSX. One line can have several statements. A hit on any counts.
// Wrap predicates as values (including undefined), evaluating each only once.
export function instrument(file, source, sites) {
  const tree = ts.createSourceFile(file, source, ts.ScriptTarget.Latest, true);
  assert.equal(tree.parseDiagnostics.length, 0);
  const lines = new Map(),
    branches = [];
  const offset = sites.size * 1_000_000;
  sites.set(file, { lines, branches });
  const edits = new Map();
  function add(position, text) {
    edits.set(position, (edits.get(position) ?? "") + text);
  }
  function line(node) {
    const number = tree.getLineAndCharacterOfPosition(node.getStart()).line;
    assert.ok(number < 500_000);
    lines.set(number, offset + number);
    return "globalThis.__agHit(" + (offset + number) + ")";
  }
  function visit(node) {
    const statement =
      ts.isVariableStatement(node) ||
      ts.isExpressionStatement(node) ||
      ts.isReturnStatement(node) ||
      ts.isThrowStatement(node) ||
      ts.isIfStatement(node) ||
      ts.isIterationStatement(node, false) ||
      ts.isSwitchStatement(node) ||
      ts.isContinueStatement(node) ||
      ts.isBreakStatement(node) ||
      ts.isTryStatement(node);
    const wrap =
      statement &&
      !(
        ts.isBlock(node.parent) ||
        ts.isSourceFile(node.parent) ||
        ts.isCaseClause(node.parent) ||
        ts.isDefaultClause(node.parent)
      );
    if (statement) add(node.getStart(), (wrap ? "{" : "") + line(node) + ";");
    const arrow = ts.isArrowFunction(node) && !ts.isBlock(node.body);
    if (arrow) add(node.body.getStart(), "(" + line(node.body) + ",");
    const logical =
      ts.isBinaryExpression(node) &&
      [
        ts.SyntaxKind.AmpersandAmpersandToken,
        ts.SyntaxKind.BarBarToken,
        ts.SyntaxKind.QuestionQuestionToken,
      ].includes(node.operatorToken.kind);
    const condition = logical
      ? node.left
      : ts.isConditionalExpression(node) || ts.isForStatement(node)
        ? node.condition
        : ts.isIfStatement(node) ||
            ts.isWhileStatement(node) ||
            ts.isDoStatement(node)
          ? node.expression
          : undefined;
    if (condition) {
      const id = offset + 500_000 + branches.length;
      assert.ok(id + 1 < offset + 1_000_000);
      branches.push(id, id + 1);
      add(condition.getStart(), "globalThis.__agHit(" + id + ",(");
    }
    ts.forEachChild(node, visit);
    if (condition)
      add(
        condition.end,
        logical &&
          node.operatorToken.kind === ts.SyntaxKind.QuestionQuestionToken
          ? "),true)"
          : "))",
      );
    if (arrow) add(node.body.end, ")");
    if (wrap) add(node.end, "}");
  }
  visit(tree);
  let result = "",
    start = 0;
  for (const at of [...edits.keys()].sort((a, b) => a - b)) {
    result += source.slice(start, at) + edits.get(at);
    start = at;
  }
  return result + source.slice(start);
}


const tracked = () => git("ls-files", "-z").split("\0").filter(Boolean);

export async function desktop(cwd, check) {
  const sites = new Map();
  const files = tracked();
  for (const file of files.filter((f) => /^desktop\/src\/.*\.tsx?$/.test(f))) {
    const path = join(cwd, file);
    writeFileSync(path, instrument(file, readFileSync(path, "utf8"), sites));
  }
  const dir = join(cwd, "hits");
  mkdirSync(dir);
  process.env.AG_HITS = dir;
  const tests = files.filter((f) =>
    /^desktop\/.*\.(test|spec)\.[cm]?[jt]s$/.test(f),
  );
  const shards = await nodeSuite(tests, (argv) => {
    if (argv.includes("--test"))
      argv.splice(1, 0, "--import", join(import.meta.dirname, "capture.mjs"));
    return check(argv, argv.includes("--test") ? cwd : process.cwd()).stdout;
  });
  for (const shard of shards) {
    const rows = await shard.run();
    assert.deepEqual(rows.map(([id]) => id).sort(), shard.ids.sort());
    assert.ok(rows.length && rows.every(([, status]) => status === "passed"));
  }
  const hits = new Set(
    readdirSync(dir).flatMap((f) => JSON.parse(readFileSync(join(dir, f)))),
  );
  const result = {};
  for (const [file, { lines, branches }] of sites) {
    const count = (ids) => ids.filter((id) => hits.has(id)).length;
    result[file] = [
      count([...lines.values()]),
      lines.size,
      count(branches),
      branches.length,
    ];
  }
  return result;
}

// LLVM assigns distinct function IDs to test and production builds. Use
// production line mappings as the denominator, then intersect test hits.
export function productionLines(cwd, files, binaries, tests) {
  function parse(data) {
    const result = new Map();
    for (const block of data.trim().split("end_of_record")) {
      if (!block.trim()) continue;
      const file = relative(cwd, block.match(/^SF:(.+)$/m)[1]);
      const lines = new Map();
      for (const [, line, hits] of block.matchAll(/^DA:(\d+),(\d+)$/gm))
        lines.set(line, Number(hits));
      assert.ok(!result.has(file));
      result.set(file, lines);
    }
    return result;
  }
  const prod = parse(binaries),
    measured = parse(tests);
  const result = {};
  for (const file of files) {
    const lines = prod.get(file);
    assert.ok(lines?.size);
    const count = [...lines.keys()].filter(
      (n) => measured.get(file)?.get(n) > 0,
    ).length;
    result[file] = [count, lines.size];
  }
  return result;
}

export function rust(cwd, check) {
  const run = (...argv) => check(argv, cwd).stdout;
  const wrapper = join(cwd, "instrument");
  writeFileSync(wrapper, '#!/bin/sh\nexec "$@" -C instrument-coverage\n', {
    mode: 0o700,
  });
  process.env.RUSTC_WORKSPACE_WRAPPER = wrapper;
  process.env.LLVM_PROFILE_FILE = join(cwd, "build-%m.profraw");
  mkdirSync(join(cwd, "desktop/dist"), { recursive: true });
  const compile = (action, ...args) => {
    const rows = run(
      "cargo",
      action,
      "--locked",
      "--offline",
      "--workspace",
      "--all-features",
      "--message-format=json",
      ...args,
    )
      .trim()
      .split("\n")
      .map((s) => JSON.parse(s));
    assert.equal(rows.at(-1)?.success, true);
    return rows.filter(
      (r) => r.executable && r.profile.test === (action === "test"),
    );
  };
  const bins = compile("build", "--bins");
  const units = compile(
    "test",
    "--no-run",
    "--bin",
    "agent-graph-service",
    "--lib",
    "--test",
    "replies",
  );
  assert.deepEqual(units.map((e) => e.target.name).sort(), [
    "agent-graph-service",
    "agent_graph_api",
    "replies",
  ]);
  const profiles = [];
  for (const [i, unit] of units.entries()) {
    process.env.LLVM_PROFILE_FILE = join(cwd, "tests-" + i + ".profraw");
    profiles.push(process.env.LLVM_PROFILE_FILE);
    const text = check(
      [unit.executable, "--test-threads=1"],
      join(
        cwd,
        unit.target.name === "agent-graph-service" ? "service" : "local-api",
      ),
    ).stdout;
    assert.match(
      text,
      /^test result: ok\. [1-9]\d* passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;/m,
    );
  }
  run("llvm-profdata", "merge", "-sparse", ...profiles, "-o", "units.profdata");
  const lcov = (artifacts) =>
    run(
      "llvm-cov",
      "export",
      "-format=lcov",
      "-instr-profile=units.profdata",
      ...artifacts.flatMap((a) => ["-object", a.executable]),
    );
  const files = tracked().filter(
    (f) =>
      /^(service|local-api|desktop\/src-tauri)\/src\/.*\.rs$/.test(f) &&
      f !== "service/src/workflow/decisions.rs",
  );
  return productionLines(cwd, files, lcov(bins), lcov(units));
}

export function meetsBaseline(before, result) {
  assert.ok(Object.keys(before).length);
  for (const [file, row] of Object.entries(before)) {
    assert.ok([2, 4].includes(row.length));
    for (const counts of [row, result[file]]) {
      assert.equal(counts.length, row.length);
      assert.ok(counts.every((n) => Number.isSafeInteger(n) && n >= 0));
      assert.ok(
        counts[0] <= counts[1] &&
          (counts.length === 2 || counts[2] <= counts[3]),
      );
    }
  }
  return Object.entries(before).every(
    ([file, row]) =>
      result[file][0] >= row[0] &&
      (row.length === 2 || result[file][2] >= row[2]),
  );
}
