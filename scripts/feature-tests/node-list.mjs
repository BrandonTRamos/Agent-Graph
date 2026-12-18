// Node 22 has no --list. Import the real module (including parameterized
// registration helpers) with test bodies disabled. Unknown DSLs fail closed.
import { registerHooks } from "node:module";
import { pathToFileURL } from "node:url";
const names = [];
export function test(name) {
  if (typeof name !== "string" || !name) throw Error();
  names.push(name);
}
export default test;
Object.assign(test, { skip: test, todo: test, only: test });
registerHooks({
  resolve(name, context, next) {
    return name === "node:test"
      ? { url: import.meta.url, shortCircuit: true }
      : next(name, context);
  },
});
import(pathToFileURL(process.argv[2])).then(async () => {
  // Drain teardown hooks for top-level resources.
  for (const hook of hooks) await hook();
  console.log(JSON.stringify(names));
});
const hooks = [];
export function after(fn) {
  hooks.push(fn);
}
