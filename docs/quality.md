# Check a change

Use Linux, Git, Node 22.24.0 with npm, and a writable temporary directory outside the checkout. From the repository root, install the locked desktop dependencies once per checkout and after dependency changes. This replaces `desktop/node_modules`.

```sh
npm --prefix desktop ci
```

Run this command after each edit.

```sh
scripts/quality
```

The command checks the current working tree, including new files under `desktop/src`. It leaves edits and the Git index in place. Strict TypeScript checks use the compiler from the desktop lockfile and write no build output. A clean report identifies the commit. A report marked `local modifications` includes edits beyond that commit. Rerun after committing or changing files.

## Read a result

- Exit 0 means all checks passed and the private report was saved.
- `FAIL` gives the first finding and preserves the check's exit status. For example, `export const count: number = null;` in `desktop/src/demo.ts` reports `desktop/src/demo.ts:1:14 TS2322` and exits 2. Change the value to a number such as `7` and rerun `scripts/quality`.
- `SETUP` means the run could not certify the checkout. Follow the remedy and rerun. Setup failures detected by the command use 78. Missing Node exits 127. A failed tool retains its status, including 128 plus the signal number for interruptions. Require a successful exit even if an earlier check printed a pass.

The `Evidence` line points to a new mode-0600 text file under the temporary directory. It includes additional findings from the failing check. The command omits raw compiler messages and replaces unsafe paths with `[source]`. To inspect full diagnostics privately, run `desktop/node_modules/.bin/tsc -p desktop --noEmit`. Delete temporary reports when finished. No run reads earlier reports.

## CI and reproduction

Agent Graph Linux checks a clean event revision on every pull request to main and push to main. After quality passes, `npm --prefix desktop run bundle` builds the Vite frontend. The standalone `npm --prefix desktop run build` still includes type checking. The [GitHub simulator and revision guards](github.md#reproduce-a-github-delivery-decision), Workflow validation, native builds and hosted tests remain separate.

Run `node --test scripts/quality.test.mjs` to exercise the command in disposable Git projects with the installed compiler. The fixtures compare local and simulated Actions results and cover correction, untrusted diagnostics, missing tools, interrupted checks and incomplete evidence.

### Initial TypeScript measurements

On Linux with Node 22.24.0 and TypeScript 5.9.3 at `e2a60ff`, all ten isolated local clones passed twice without retries or working tree changes. Median wall time was 4.19 seconds cold (first check after installation) and 3.78 seconds warm (immediate repeat). The locked offline npm install took a separate median 1.57 seconds. The host shared CPU with other builds and retained its OS and npm caches.

The clean run checked 43 files and printed five lines. Adding the example mismatch to the full checkout produced six lines and exit 2, with the original edit intact. Correcting it passed with 44 files. The clean checkout also passed with the Actions environment set to its actual commit.
