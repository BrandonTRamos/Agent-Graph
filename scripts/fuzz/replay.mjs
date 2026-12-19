import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { execute } from "../feature-tests/process.mjs";
import { build } from "./rust.mjs";
import { worker } from "./suite.mjs";
import { version, checkRecipe } from "./cases.mjs";

const [v, target, tuple, ...extra] = process.argv.slice(2);
const scratch = mkdtempSync(join(tmpdir(), "replay-"));
async function command(argv, allowed = [0], limit = 900000) {
  const result = await execute(argv, undefined, limit, scratch);
  if (result.reason || !allowed.includes(result.status)) throw Error();
  return result;
}
try {
  if (v !== version || extra.length) throw Error();
  const recipe = checkRecipe(target, tuple.split("-").map(Number));
  const binary = await build(async (argv) => (await command(argv)).stdout);
  const result = await command(
    [...worker(target, "example", binary), recipe.join("-")],
    [0, 1],
    60000,
  );
  const rows = JSON.parse(result.stdout);
  if (
    rows.length !== 1 ||
    rows[0].id !== "example" ||
    (rows[0].failure === null) !== (result.status === 0)
  )
    throw Error();
  console.log(
    result.status ? "FAIL" : "PASS",
    version,
    target,
    recipe.join("-"),
  );
  process.exitCode = result.status;
} catch {
  console.log("SETUP incomplete replay");
  process.exitCode = 78;
} finally {
  rmSync(scratch, { recursive: true, force: true });
}
