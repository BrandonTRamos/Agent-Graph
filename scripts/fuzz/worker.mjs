import { AssertionError } from "node:assert";
import { cases, checkRecipe } from "./cases.mjs";
import { checks } from "./check.mjs";

const [target, seed, binary, only] = process.argv.slice(2);
const plan = only
  ? [
      {
        id: "example",
        recipe: checkRecipe(target, only.split("-").map(Number)),
      },
    ]
  : cases(target, seed);
function failureOf(recipe) {
  try {
    checks[target](binary, recipe);
    return null;
  } catch (e) {
    if (!(e instanceof AssertionError)) throw e;
    return e.message.split("\n", 1)[0];
  }
}

// Preserve the variant and the failed property. Try deleting the chain,
// payload and nesting before halving each remaining parameter.
function reduce(original, failure) {
  let best = original;
  let budget = 10;
  try {
    for (let i = 1; i < 4; i++) {
      for (
        let value = 0;
        value < best[i] && budget > 0;
        value = Math.floor(best[i] / 2)
      ) {
        budget--;
        const next = best.with(i, value);
        if (failureOf(next) === failure) best = next;
        else if (value !== 0 || best[i] === 1) break;
      }
    }
  } catch {
    /* Keep the last witnessed example on any reduction error. */
  }
  return best;
}
const rows = plan.map(({ id, recipe }) => {
  const failure = failureOf(recipe);
  return failure
    ? { id, failure, smallest: reduce(recipe, failure) }
    : { id, failure: null };
});
console.log(JSON.stringify(rows));
process.exitCode = rows.some((row) => row.failure !== null) ? 1 : 0;
