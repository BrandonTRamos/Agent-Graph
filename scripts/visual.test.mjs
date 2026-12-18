import test from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { existsSync, mkdtempSync, rmSync, readFileSync } from "node:fs";
import { verify } from "./feature-tests/contract.mjs";
import { artifactLine } from "./visual/artifacts.mjs";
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
function verdict(visual, failedName) {
  const failed = ids[names.indexOf(failedName)];
  const group = {
    name: "visual",
    visual,
    status: failed ? "FAIL" : "PASS",
    exit: failed ? 1 : 0,
    passed: ids.filter((id) => id !== failed),
    failed: failed ? [failed] : [],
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
  const root = mkdtempSync(join(tmpdir(), "inspect-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const expected = "00".repeat(96 * 64 * 3);
  const actual = "ff" + expected.slice(2);
  for (const [name, x, y] of [
    ["gate", 616, 747],
    ["edit", 1024, 800],
  ]) {
    const frames = names.map(cleanFrame);
    const frame = frames.find((f) => f.name === name);
    frame.changed = 1;
    assert.equal(verdict(frames, name), 78);
    const out = join(root, name);
    const restore = (input) =>
      execFileSync(process.execPath, ["scripts/visual/artifacts.mjs", out], {
        input,
        stdio: "pipe",
      });
    for (const [left, top] of [
      [x + 1, y],
      [x, y + 1],
    ]) {
      frame.crop = { x: left, y: top, expected, actual };
      assert.equal(verdict(frames, name), 78);
      assert.throws(() => artifactLine(frame), /Invalid comparison/);
      assert.throws(() =>
        restore(`Pixels-v1 ${name} ${left} ${top} ${expected} ${actual}\n`),
      );
    }
    frame.crop = { x, y, expected, actual };
    assert.equal(verdict(frames, name), 42);
    const line = artifactLine(frame) + "\n";
    assert.equal(line, `Pixels-v1 ${name} ${x} ${y} ${expected} ${actual}\n`);
    assert.throws(() => restore(`Pixels-v1 ${x} ${y} ${expected} ${actual}\n`));
    assert.throws(() => restore(line.replace(name, "unknown")));
    assert.throws(() => restore(line + line));
    assert.throws(() => restore(line.slice(0, -2)));
    assert.equal(existsSync(out), false);
    restore(line);
    for (const file of ["actual", "expected", "difference"]) {
      const pixels = readFileSync(join(out, file + ".ppm"));
      assert.equal(pixels.length, 96 * 64 * 3 + 13);
      assert.equal(pixels[13], file === "expected" ? 0 : 255);
    }
    frame.crop.actual += "00";
    assert.equal(verdict(frames, name), 78);
  }
});
