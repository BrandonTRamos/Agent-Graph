// Loaded only by instrumented test processes in the disposable copy.
import { writeFileSync } from "node:fs";
import { randomUUID } from "node:crypto";
import { join } from "node:path";

const hits = new Set();
globalThis.__agHit = function (id, value, nullish) {
  hits.add(
    arguments.length === 1
      ? id
      : id + Number(nullish ? value != null : !!value),
  );
  return value;
};
process.on("exit", () => {
  writeFileSync(
    join(process.env.AG_HITS, randomUUID()),
    JSON.stringify([...hits]),
    { flag: "wx", mode: 0o600 },
  );
});
