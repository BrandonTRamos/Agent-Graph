import test from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { mkdtempSync, rmSync, readFileSync } from "node:fs";
import { verify } from "./feature-tests/contract.mjs";
import { createHash } from "node:crypto";

const names = ["edit", "large", "gate", "reviews", "failure", "replay"];
const pins = JSON.parse(readFileSync("scripts/test-inventory.json")).visual;
const ids = names.map((name) =>
  createHash("sha256")
    .update(pins.find((id) => id.startsWith("webkit-v1/" + name + "@")))
    .digest("hex"),
);
const context = { head: "a".repeat(40) },
  nonce = "sample";
function cleanFrame(name, index) {
  return {
    name,
    changed: 0,
    errors: [],
    checks: [
      "theme",
      "cards",
      "edges",
      "overlap",
      "connections",
      "labels",
      "controls",
      ...[
        ["rail"],
        ["description"],
        ["approval", "focus"],
        ["reviewers"],
        ["failure"],
        ["replay"],
      ][index],
    ],
  };
}
function verdict(visual, failed = false) {
  const group = {
    name: "visual",
    visual,
    status: failed ? "FAIL" : "PASS",
    exit: failed ? 1 : 0,
    passed: failed ? ids.slice(1) : ids,
    failed: failed ? [ids[0]] : [],
    signal: null,
    durationMs: 1,
    expected: ids,
    executed: ids,
    ignored: [],
    skipped: [],
  };
  return verify(
    { context, nonce, expected: { visual: ids } },
    JSON.stringify({ context, nonce, groups: [group] }),
  );
}
test("visual evidence requires each measured frame and blocks unexplained differences", () => {
  const clean = names.map(cleanFrame);
  assert.equal(verdict(clean), 0);
  assert.equal(verdict([{ ...clean[0], checks: [] }, ...clean.slice(1)]), 78);
  assert.equal(verdict(clean.slice(1)), 78);
  assert.equal(verdict(clean.toReversed()), 78);
  for (const change of [{ changed: 1 }, { changed: -1 }, { errors: ["focus"] }])
    assert.equal(verdict([{ ...clean[0], ...change }, ...clean.slice(1)]), 78);
});

test("a visual repair preserves a bounded inspectable crop after Command teardown", (t) => {
  const frames = names.map(cleanFrame);
  const first = frames[0];
  first.changed = 1;
  assert.equal(verdict(frames, true), 78);
  first.crop = {
    x: 8,
    y: 24,
    expected: "00".repeat(96 * 64 * 3),
    actual: "ff" + "00".repeat(96 * 64 * 3 - 1),
  };
  assert.equal(verdict(frames, true), 42);
  const root = mkdtempSync(join(tmpdir(), "inspect-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const out = join(root, "comparison");
  const line =
    "Pixels-v1 8 24 " + first.crop.expected + " " + first.crop.actual + "\n";
  const restore = (input) =>
    execFileSync(process.execPath, ["scripts/visual/artifacts.mjs", out], {
      input,
      stdio: "pipe",
    });
  assert.throws(() => restore(line + line));
  assert.throws(() => restore(line.slice(0, -2)));
  restore(line);
  for (const file of ["actual", "expected", "difference"]) {
    const pixels = readFileSync(join(out, file + ".ppm"));
    assert.equal(pixels.length, 96 * 64 * 3 + 13);
    assert.equal(pixels[13], file === "expected" ? 0 : 255);
  }
  first.crop.actual += "00";
  assert.equal(verdict(frames, true), 78);
});
