import { execFileSync } from "node:child_process";
import { lstatSync, realpathSync } from "node:fs";
import { resolve } from "node:path";

export function sources(patterns) {
  return execFileSync("git", ["ls-files", "-zco", "--exclude-standard", "--", ...patterns], {
    encoding: "utf8",
    stdio: "pipe",
  })
    .split("\0")
    .filter((file) => file && lstatSync(file, { throwIfNoEntry: false })?.isFile()
      && realpathSync(file) === resolve(file));
}
