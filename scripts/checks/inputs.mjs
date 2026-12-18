import { execFileSync } from "node:child_process";
import { lstatSync, realpathSync } from "node:fs";
import { createRequire } from "node:module";
import { resolve } from "node:path";

export function trackedAndNew(patterns) {
  return execFileSync("git", ["ls-files", "-zco", "--exclude-standard", "--", ...patterns], {
    encoding: "utf8",
    stdio: "pipe",
  })
    .split("\0")
    .filter(Boolean);
}

export function desktopFiles() {
  return trackedAndNew(["desktop"]).filter(
    (file) =>
      lstatSync(file, { throwIfNoEntry: false })?.isFile() && realpathSync(file) === resolve(file),
  );
}

export function sourcePath(file) {
  return /^[a-zA-Z0-9_./-]{1,200}$/.test(file) &&
    file.split("/").every((part) => part && part !== "." && part !== "..")
    ? file
    : "[source]";
}

export const desktopRequire = createRequire(new URL("../../desktop/package.json", import.meta.url));

export function verifyVersion(name, version) {
  const lock = desktopRequire("./package-lock.json");
  if (typeof version !== "string" || version !== lock.packages["node_modules/" + name].version) {
    throw new Error("Desktop tool version mismatch");
  }
}
