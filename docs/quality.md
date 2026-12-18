# Check a change

Use Linux, Git, Node 22.24.0 with npm, and a writable temporary directory outside the checkout. From the repository root, install the locked desktop dependencies once per checkout and after dependency changes. This replaces `desktop/node_modules`.

```sh
npm --prefix desktop ci
```

Install Rust 1.100.1 with rustfmt and Clippy. On Ubuntu 24.04, install the native development packages from [Agent Graph Linux](../.github/workflows/ci.yml), including pkg-config and a C toolchain. These commands select Rust in the current shell and fetch the locked Linux dependencies before checking offline. Repeat the fetch after lockfile changes.

```sh
rustup toolchain install 1.100.1 --profile minimal --component rustfmt --component clippy
export RUSTUP_TOOLCHAIN=1.100.1
cargo fetch --locked --target x86_64-unknown-linux-gnu
```

Run this command after each edit.

```sh
scripts/quality
```

The command checks the current working tree, including new files under `desktop/src`. It leaves edits and the Git index in place. Strict TypeScript checks use the compiler from the desktop lockfile and write no build output. A clean report identifies the commit. A report marked `local modifications` includes edits beyond that commit. Rerun after committing or changing files.

## Rust checks

Rustfmt checks every tracked or new, non-ignored Rust file with edition 2024, including the desktop's `include!("app.rs")` source. To correct drift, run `rustfmt --edition 2024 <file>` and review the diff.

Clippy runs offline with `--locked --workspace --all-targets --all-features -- -D warnings`. This includes the desktop automation binary, service, shared API and tests. A pass requires a completed Cargo build report and a compiler artifact for each target in Cargo metadata. Failure counts describe the selected targets. The check can stop before compiling them all.

Tauri generates schemas and expects frontend assets during compilation. Quality copies current Rust workspace inputs to a private directory under `target/quality` (or `CARGO_TARGET_DIR`), supplies an empty asset directory there and removes the copy after checking. Cargo keeps its compilation cache. Existing `desktop/dist` and `desktop/src-tauri/gen` stay untouched. CI builds the actual frontend and native client separately.

The shared API crate forbids unsafe code and denies `clippy::unwrap_used`. Use safe operations such as `slice.get(index)`, match missing values or propagate errors with `?`. The regression test in `cargo test --locked -p agent-graph-api --test replies` verifies an invalid bearer token returns a header error before opening a socket.

### Rust baseline and verification

At `cf67fd8`, Rust 1.100.1 reported 119 rustfmt diff hunks across 14 service files. The included desktop file passed separately. Locked Clippy with all targets, all features and denied warnings passed with no findings after supplying an empty frontend directory in a disposable copy. The formatting-only commit `ca2e02a` corrects the drift without exemptions.

The command tests in `node --test scripts/quality.test.mjs` run in Agent Graph Linux. Each pair checks an isolated violation against the actual workspace, then verifies its correction. Formatting drift in the included desktop source exits 1. A boolean assertion comparison in a test, unsafe indexing and an unchecked unwrap in the API each exit 101 with the corresponding rule and location. The command reports setup errors separately when Cargo is interrupted or its output is incomplete.

At `84edcc9` a fresh Linux clone without `dist`, `gen` or a Cargo target cache passed `scripts/quality` in 85.85 seconds, then 13.53 seconds warm. These single observations used cached offline dependencies, the Host's native development overlay and shared CPU. The seven-line report covered 43 TypeScript files, 72 Rust files and 21 Cargo targets. No desktop output directories appeared. A further run with simulated Actions variables preserved the hashes of existing frontend, schema and unrelated target files. All 18 command tests passed locally. These measurements precede the desktop lint integration.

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
