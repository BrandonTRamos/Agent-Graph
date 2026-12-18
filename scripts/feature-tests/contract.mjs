import { verifiedBenchmark } from "./benchmark.mjs";
import { verifiedVisual } from "./visual.mjs";
import { verifiedStress } from "./stress.mjs";
import { isDeepStrictEqual as equal } from "node:util";
import { verifiedCoverage } from "./decisions.mjs";
import { checkpoints, groups } from "./suites.mjs";
function same(ids, expected) {
  return Array.isArray(ids) && equal([...ids].sort(), [...expected].sort());
}

// Only compare with a plan owned by the caller, never one read from the report.
export function verify({ context, nonce, expected, campaigns }, bytes) {
  try {
    if (
      !context ||
      !/^[a-f0-9]{40}$/.test(context.head) ||
      !nonce ||
      typeof bytes !== "string" ||
      bytes.length > 4 << 20
    )
      return 78;
    const report = JSON.parse(bytes);
    if (
      report.reason !== undefined ||
      JSON.stringify(report) !== bytes ||
      !equal(context, report.context) ||
      nonce !== report.nonce
    )
      return 78;
    const names = Object.keys(expected);
    if (
      !names.length ||
      !same(
        report.groups.map((g) => g.name),
        names,
      )
    )
      return 78;
    let code = 0;
    for (const g of report.groups) {
      const ids = expected[g.name];
      if (
        g.name === "fuzz" &&
        (!campaigns?.length ||
          !equal(g.campaigns, campaigns) ||
          campaigns.some(
            (c) =>
              c.seed !== context.head ||
              c.cases !== c.completed ||
              !Number.isSafeInteger(c.durationMs) ||
              c.durationMs < 0 ||
              c.durationMs > 60000,
          ) ||
          campaigns.reduce((n, c) => n + c.cases, 0) !== ids.length ||
          campaigns.flatMap((c) => c.failures).length !== g.failed.length)
      )
        return 78;
      if (
        g.reason !== undefined ||
        !Object.hasOwn(groups, g.name) ||
        g.durationMs > groups[g.name] * 1000 ||
        !Array.isArray(ids) ||
        !ids.length ||
        ids.some(
          (id) => typeof id !== "string" || !/^[a-f0-9]{64}$/.test(id),
        ) ||
        new Set(ids).size !== ids.length ||
        !same(g.expected, ids) ||
        !same(g.executed, ids) ||
        !Array.isArray(g.passed) ||
        !Array.isArray(g.failed) ||
        !same([...g.passed, ...g.failed], ids) ||
        !equal(g.ignored, []) ||
        !equal(g.skipped, []) ||
        !Number.isSafeInteger(g.durationMs) ||
        g.durationMs < 0 ||
        g.signal !== null
      )
        return 78;
      if (g.name === "benchmark" && !verifiedBenchmark(g)) return 78;
      if (g.name === "visual" && !verifiedVisual(g)) return 78;
      if (g.name === "stress" && !verifiedStress(g, context.head)) return 78;
      if (g.name === "decisions" && !verifiedCoverage(g)) return 78;
      if (g.failed.length && Object.hasOwn(checkpoints, g.name)) {
        if (![...checkpoints[g.name], "teardown"].includes(g.interaction))
          return 78;
      } else if (g.interaction !== undefined) return 78;
      if (g.failed.length) {
        if (g.status !== "FAIL" || ![1, 101].includes(g.exit)) return 78;
        code = 42;
      } else if (g.status !== "PASS" || g.exit !== 0) return 78;
    }
    return code;
  } catch {
    return 78;
  }
}
