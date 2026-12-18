import { cases, targets, version, checkRecipe } from "./cases.mjs";
import { build } from "./rust.mjs";
import { join } from "node:path";

export function worker(target, seed, binary) {
  return [
    "sh",
    "-ec",
    'ulimit -v 1048576; ulimit -f 8192; exec "$@"',
    "fuzz",
    process.execPath,
    "--disable-wasm-trap-handler",
    "--max-old-space-size=128",
    join(import.meta.dirname, "worker.mjs"),
    target,
    seed,
    binary,
  ];
}

export function fuzzSuites(head) {
  // Inventory slots are stable across commits. A report binds their exact
  // inputs through the full candidate SHA and generator version.
  const seed = head ?? "listing";
  let binary;
  return Object.keys(targets).map((target) => {
    const plan = cases(target, seed);
    const campaign = {
      target,
      version,
      seed,
      cases: plan.length,
      completed: 0,
      failures: [],
    };
    return {
      ids: plan.map((c) => c.id),
      campaign,
      async run(command) {
        if (!/^[a-f0-9]{40}$/.test(seed)) throw Error();
        binary ??= await build(command);
        const started = performance.now();
        const rows = JSON.parse(
          await command(worker(target, seed, binary), [0, 1], undefined, 60000),
        );
        campaign.durationMs = Math.ceil(performance.now() - started);
        if (!Array.isArray(rows) || rows.length !== plan.length) throw Error();
        return plan.map(({ id, recipe }, index) => {
          const row = rows[index];
          if (row.id !== id) throw Error();
          campaign.completed++;
          if (row.failure === null) return [id, "passed"];
          const smallest = checkRecipe(target, row.smallest);
          if (
            smallest[0] !== recipe[0] ||
            smallest.some((v, i) => v > recipe[i]) ||
            typeof row.failure !== "string" ||
            !/^[a-zA-Z ]{1,32}$/.test(row.failure)
          )
            throw Error();
          campaign.failures.push({
            index,
            original: recipe,
            smallest,
            property: row.failure,
            replay: [
              "node scripts/fuzz/replay.mjs",
              version,
              target,
              smallest.join("-"),
            ].join(" "),
          });
          return [id, "failed"];
        });
      },
    };
  });
}
