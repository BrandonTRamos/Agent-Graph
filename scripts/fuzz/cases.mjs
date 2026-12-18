import { createHash } from "node:crypto";
import corpus from "./corpus.json" with { type: "json" };

export const version = "v1";
export const targets = { graph: 6, input: 13, replay: 4, provider: 10 };
export const floor = 16;
export function checkRecipe(target, r) {
  const limits = [targets[target] - 1, 12, 65536, 6];
  if (
    !Object.hasOwn(targets, target) ||
    !Array.isArray(r) ||
    r.length !== limits.length ||
    r.some((v, i) => !Number.isSafeInteger(v) || v < 0 || v > limits[i])
  )
    throw Error("invalid recipe");
  return r;
}

export function cases(target, seed) {
  const fixed = corpus[target];
  if (
    !fixed?.length ||
    new Set(fixed.map((r) => r[0])).size !== targets[target]
  )
    throw Error("incomplete corpus");
  const generated = Array.from({ length: 16 }, (_, i) => {
    const b = createHash("sha256")
      .update([version, seed, target, i].join("/"))
      .digest();
    return [
      b[0] % targets[target],
      b[1] % 13,
      b.readUInt16BE(2) % 513,
      b[4] % 7,
    ];
  });
  if (generated.length < floor || generated.length > 32)
    throw Error("incomplete campaign");
  return [...fixed, ...generated].map((recipe, i) => ({
    id:
      "fuzz/" +
      version +
      "/" +
      target +
      "/" +
      (i < fixed.length
        ? "fixed-" + recipe.join("-")
        : "generated-" + (i - fixed.length)),
    recipe: checkRecipe(target, recipe),
  }));
}
