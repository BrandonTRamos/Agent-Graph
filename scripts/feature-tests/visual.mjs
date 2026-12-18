import { validCrop, viewport } from "../visual/artifacts.mjs";
import { readFileSync, statSync } from "node:fs";
import { createHash } from "node:crypto";
import { isDeepStrictEqual as equal } from "node:util";

const assertions = {
  edit: ["rail"],
  large: ["description"],
  gate: ["approval", "focus"],
  reviews: ["reviewers"],
  failure: ["failure"],
  replay: ["replay"],
};
const names = Object.keys(assertions);
// Bind the actual reference bytes to the frozen inventory, including on readback.
function references() {
  return names.map((name) => {
    const id = "webkit-v1/" + name;
    const file = "scripts/visual/" + id + ".png";
    const stat = statSync(file, { throwIfNoEntry: false });
    if (!stat?.isFile() || stat.size > 4 << 20)
      throw Object.assign(Error(), { visualSetup: "missing" });
    return id + "@" + hash(readFileSync(file));
  });
}
const hash = (id) => createHash("sha256").update(id).digest("hex");
const failed = (frame) => frame.changed > 0 || frame.errors.length > 0;
export function verifiedVisual(group) {
  const ids = references();
  const frames = group.visual;
  if (!Array.isArray(frames) || frames.length !== names.length) return false;
  const failures = [];
  for (const [index, frame] of frames.entries()) {
    const { name, changed, errors } = frame;
    const size = viewport(name);
    if (
      name !== names[index] ||
      !size ||
      !Number.isSafeInteger(changed) ||
      changed < 0 ||
      changed > size.width * size.height ||
      !Array.isArray(errors) ||
      new Set(errors).size !== errors.length ||
      !equal(frame.checks, [
        "theme",
        "cards",
        "edges",
        "overlap",
        "connections",
        "labels",
        "controls",
        ...assertions[name],
      ]) ||
      !errors.every((e) => frame.checks.includes(e))
    )
      return false;
    if (failed(frame) && !failures.length) {
      if (
        !validCrop(name, frame.crop) ||
        changed > 0 !== (frame.crop.actual !== frame.crop.expected)
      )
        return false;
    } else if (frame.crop !== undefined) return false;
    if (failed(frame)) failures.push(hash(ids[index]));
  }
  return equal(group.expected, ids.map(hash)) && equal(group.failed, failures);
}
export function visualSuite() {
  const ids = references();
  return [
    {
      ids,
      async run(command) {
        const lines = (
          await command(["sh", "scripts/smoke.sh", "--visual"], [0, 1, 78])
        )
          .trimEnd()
          .split("\n");
        const rows = lines.filter((line) => line.startsWith("Visual "));
        if (rows.length !== 1 || rows[0] !== lines.at(-1)) throw Error();
        if (rows[0].startsWith("Visual setup="))
          throw Object.assign(Error(), {
            visualSetup: rows[0].slice("Visual setup=".length),
          });
        this.visual = JSON.parse(rows[0].slice(7));
        return this.visual.map((frame, i) => [
          ids[i],
          failed(frame) ? "failed" : "passed",
        ]);
      },
    },
  ];
}
