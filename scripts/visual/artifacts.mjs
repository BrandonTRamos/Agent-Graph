// Fixed-size RGB only. Never write candidate-supplied filenames, headers or metadata.
import { mkdirSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

export function validCrop(crop) {
  if (!crop || Object.keys(crop).length !== 4) return false;
  const { x, y, expected, actual } = crop;
  return (
    Number.isInteger(x) &&
    x >= 0 &&
    x <= 1120 - 96 &&
    Number.isInteger(y) &&
    y >= 0 &&
    y <= 864 - 64 &&
    [expected, actual].every(
      (s) =>
        typeof s === "string" &&
        s.length === 96 * 64 * 6 &&
        /^[a-f0-9]+$/.test(s),
    )
  );
}

export function artifactLine(frame) {
  if (!validCrop(frame.crop)) throw Error("Invalid comparison");
  const { x, y, expected, actual } = frame.crop;
  return ["Pixels-v1", x, y, expected, actual].join(" ");
}
if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(resolve(process.argv[1])).href
) {
  const dir = process.argv[2];
  let input = "";
  for await (const chunk of process.stdin) {
    input += chunk;
    if (input.length > 256 * 1024) throw Error("Output too large");
  }
  const lines = input.split("\n").filter((s) => s.startsWith("Pixels-v1 "));
  const [, x, y, expected, actual, ...extra] = (lines[0] ?? "").split(" ");
  if (
    lines.length !== 1 ||
    extra.length ||
    !validCrop({ x: +x, y: +y, expected, actual })
  )
    throw Error("Expected one complete Pixels-v1 record");
  const a = Buffer.from(expected, "hex"),
    b = Buffer.from(actual, "hex");
  const diff = Buffer.alloc(a.length);
  for (let i = 0; i < a.length; i += 3)
    if (!a.subarray(i, i + 3).equals(b.subarray(i, i + 3))) diff[i] = 255;
  mkdirSync(dir, { mode: 0o700 });
  for (const [name, pixels] of Object.entries({
    expected: a,
    actual: b,
    difference: diff,
  }))
    writeFileSync(
      resolve(dir, name + ".ppm"),
      Buffer.concat([Buffer.from("P6\n96 64\n255\n"), pixels]),
      { mode: 0o600, flag: "wx" },
    );
}
