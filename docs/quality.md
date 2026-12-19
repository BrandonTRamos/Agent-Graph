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

The command checks the current working tree. Desktop checks discover tracked files and new, non-ignored regular files. TypeScript also resolves explicitly listed inputs and imports. It leaves edits and the Git index in place. Strict TypeScript checks use the compiler from the desktop lockfile and write no build output. A clean report identifies the commit. A report marked `local modifications` includes edits beyond that commit. Rerun after committing or changing files.

## Rust checks

Rustfmt checks every tracked or new, non-ignored Rust file with edition 2024, including the desktop's `include!("app.rs")` source. To correct drift, run `rustfmt --edition 2024 <file>` and review the diff.

Clippy runs offline with `--locked --workspace --all-targets --all-features -- -D warnings`. This includes the desktop automation binary, service, shared API and tests. A pass requires a completed Cargo build report and a compiler artifact for each target in Cargo metadata. Failure counts describe the selected targets. The check can stop before compiling them all.

Tauri generates schemas and expects frontend assets during compilation. Locally, quality copies current Rust workspace inputs to a private directory under `target/quality` (or `CARGO_TARGET_DIR`), supplies an empty asset directory there and removes the copy after checking. Cargo keeps its compilation cache. Existing `desktop/dist` and `desktop/src-tauri/gen` stay untouched. CI builds the actual frontend and native client separately.

The shared API crate forbids unsafe code and denies `clippy::unwrap_used`. Use safe operations such as `slice.get(index)`, match missing values or propagate errors with `?`. The regression test in `cargo test --locked -p agent-graph-api --test replies` verifies an invalid bearer token returns a header error before opening a socket.

### Rust baseline and verification

At `cf67fd8`, Rust 1.100.1 reported 119 rustfmt diff hunks across 14 service files. The included desktop file passed separately. Locked Clippy with all targets, all features and denied warnings passed with no findings after supplying an empty frontend directory in a disposable copy. The formatting-only commit `ca2e02a` corrects the drift without exemptions.

The command tests in `node --test scripts/quality.test.mjs` run in Agent Graph Linux. Each pair checks an isolated violation against the actual workspace, then verifies its correction. Formatting drift in the included desktop source exits 1. A boolean assertion comparison in a test, unsafe indexing and an unchecked unwrap in the API each exit 101 with the corresponding rule and location. The command reports setup errors separately when Cargo is interrupted or its output is incomplete.

At `84edcc9` a fresh Linux clone without `dist`, `gen` or a Cargo target cache passed `scripts/quality` in 85.85 seconds, then 13.53 seconds warm. These single observations used cached offline dependencies, the Host's native development overlay and shared CPU. The seven-line report covered 43 TypeScript files, 72 Rust files and 21 Cargo targets. No desktop output directories appeared. A further run with simulated Actions variables preserved the hashes of existing frontend, schema and unrelated target files. All 18 command tests passed locally. These measurements precede the desktop lint integration.

## Read a result

- Exit 0 means all checks passed and the private report was saved.
- `FAIL` gives the first finding and preserves the check's exit status. For example, `export const count: number = null;` in `desktop/src/demo.ts` reports `desktop/src/demo.ts:1:14 TS2322` and exits 2. Change the value to a number such as `7` and rerun `scripts/quality`.
- `SETUP` means the run could not certify the checkout. Follow the remedy and rerun. Setup failures detected by the command use 78. Missing Node exits 127. A Node version other than 22.24.0 stops before loading the checks and exits 78. A failed tool retains its status, including 128 plus the signal number for interruptions. Require a successful exit even if an earlier check printed a pass.

If HEAD or the reported Git status changes during a check, the command discards the results and reports a Git setup problem. It keeps a failing tool’s status. Git status cannot detect every edit to an already modified file. Avoid concurrent edits.

The `Evidence` line points to a new mode-0600 text file under the temporary directory. It includes additional findings from the failing check. The command omits raw compiler messages and replaces unsafe paths with `[source]`. To inspect full diagnostics privately, run `desktop/node_modules/.bin/tsc -p desktop --noEmit`. Delete temporary reports when finished. No run reads earlier reports.

## CI and reproduction

Agent Graph Linux checks a clean event revision on every pull request to main and push to main. After quality passes, `npm --prefix desktop run bundle` builds the Vite frontend. The standalone `npm --prefix desktop run build` still includes type checking. The [GitHub simulator and revision guards](github.md#reproduce-a-github-delivery-decision), Workflow validation, native builds and hosted tests remain separate.

Run `node --test scripts/quality.test.mjs` to exercise the command in disposable Git projects with the installed compiler. The fixtures compare local and simulated Actions results and cover correction, untrusted diagnostics, missing tools, interrupted checks and incomplete evidence.

### Required check on main

On 2026-12-18, [PR #85](https://github.com/BrandonTRamos/Agent-Graph/pull/85) passed Agent Graph Linux at [cf67fd8](https://github.com/BrandonTRamos/Agent-Graph/actions/runs/50354854243), [61a9172](https://github.com/BrandonTRamos/Agent-Graph/actions/runs/50358070027) and [1da9e1f](https://github.com/BrandonTRamos/Agent-Graph/actions/runs/50359500029). After [39de8b0 failed](https://github.com/BrandonTRamos/Agent-Graph/actions/runs/50362411875), [45eb982 passed](https://github.com/BrandonTRamos/Agent-Graph/actions/runs/50364820590/job/155376038899) with the repaired integration. The job's publisher matched GitHub's `github-actions` app (15368).

Before enforcement, `main` at `61135d7` had no classic protection, applicable rulesets, required reviews, checks or bypass grants. Merge commits, squash and rebase were enabled. Auto-merge, automatic branch deletion and always suggesting branch updates were off. There was no merge queue. These merge settings and the review policy stayed unchanged.

[Repository ruleset 29932045](https://github.com/BrandonTRamos/Agent-Graph/rules/29932045) is active only on `refs/heads/main`. Its sole requirement is `Agent Graph Linux` from app 15368, with no bypass actors or branch-update requirement. The effective rules endpoint returned this rule for main and none for the integration branch. Check both the effective policy and the editable rule as an administrator.

```sh
gh api repos/BrandonTRamos/Agent-Graph/rules/branches/main
gh api repos/BrandonTRamos/Agent-Graph/rulesets/29932045
```

The Host's Maintainer grant uses the GitHub CLI login, with no release configured. The active login, `BrandonTRamos`, was the sole listed collaborator and an admin. On 2026-12-18, [disposable PR #86](https://github.com/BrandonTRamos/Agent-Graph/pull/86) targeted main as a non-draft with auto-merge off. All three revisions were conflict-free. GitHub reported no review decision and `viewerCanMergeAsAdmin: false` throughout.

| Head and Actions evidence | Change relative to the previous revision | Required Linux check when inspected | GitHub `mergeStateStatus` |
| --- | --- | --- | --- |
| [78e1f57](https://github.com/BrandonTRamos/Agent-Graph/actions/runs/50366811414) | Added a marker and a deliberate type error to `45eb982` | Pending, app 15368 | `BLOCKED` |
| [626b821](https://github.com/BrandonTRamos/Agent-Graph/actions/runs/50366923492/job/155383390510) | Removed the type error, leaving only the marker | Success | `CLEAN` |
| [e1c089a](https://github.com/BrandonTRamos/Agent-Graph/actions/runs/50368480588/job/155388801089) | Added one line to the marker | Pending on a new job | `BLOCKED` |

The corrected head was eligible for an ordinary merge. Its success did not carry forward to the marker edit. We closed the PR unmerged while the new job was pending, confirmed the closed head and deleted only the probe branch. We attempted no merge or bypass.

The empty bypass list covers ordinary contributors too. No second writer or live Workflow merge was exercised. Administrators can still edit the rule. GitHub binds the job name and publisher, so independently review changes to CI triggers, job names, conditions, scripts and tests on the exact proposed revision. Keep the job unique and unconditional. GitHub can accept skipped or neutral checks. The delivery Workflow separately requires success on the reviewed head.

For rollback, compare the current ruleset with the scope above. If unchanged, delete only ruleset 29932045 in **Settings → Rules → Rulesets**. If other protections have since been added to it, edit out only the `Agent Graph Linux` entry for app 15368. Recheck the effective rules on main and confirm that unrelated protections and merge settings survived. Keep CI and the Workflow's own merge checks enabled.

### Initial TypeScript measurements

On Linux with Node 22.24.0 and TypeScript 5.9.3 at `e2a60ff`, all ten isolated local clones passed twice without retries or working tree changes. Median wall time was 4.19 seconds cold (first check after installation) and 3.78 seconds warm (immediate repeat). The locked offline npm install took a separate median 1.57 seconds. The host shared CPU with other builds and retained its OS and npm caches.

The clean run checked 43 files and printed five lines. Adding the example mismatch to the full checkout produced six lines and exit 2, with the original edit intact. Correcting it passed with 44 files. The clean checkout also passed with the Actions environment set to its actual commit.

## Desktop lint and formatting

After strict TypeScript, the command checks JavaScript and TypeScript under `desktop/src` and `desktop/test` with ESLint. Prettier checks the same code, CSS and HTML in both trees, source JSON, the desktop HTML entry points and the desktop package, TypeScript and ESLint configuration. Recorded JSON test data and the generated npm lockfile keep their original serialization. The checks include uncommitted files, use the locked tools and never run a fixer.

| Finding | Correction |
| --- | --- |
| `react-hooks/rules-of-hooks` | Call Hooks at the top level of a component or custom Hook before early returns. Put conditional work inside the effect. |
| `react-hooks/exhaustive-deps` | Include each reactive input. When an object changes identity on every update, depend on the specific fields you read. Use an Effect Event for non-reactive work that needs current values. |
| `@typescript-eslint/no-unused-vars` | Remove an unused binding or use it. Preserve any necessary side effects. |
| `@typescript-eslint/no-explicit-any` | Declare the actual type, or use `unknown` and narrow it before access. |
| Prettier | Correct syntax first. To apply formatting deliberately, run `desktop/node_modules/.bin/prettier --write desktop/src/Projects.tsx` with the reported file in place of the example. Review the diff. |

For full lint diagnostics, run `(cd desktop && node_modules/.bin/eslint src test)`. ESLint findings and formatting differences exit 1. A Prettier syntax error exits 2. Rerun `scripts/quality` after correcting the first failing check.

### Desktop service access

The [service owns Run state](adr/0002-persistent-linux-service.md). In components and helpers, import the [shared client](../desktop/src/service.ts). Use `useService()` for Watch updates and Run controls. For other requests, pass a typed operation to `invokeOperation`, for example `invokeOperation<WorkflowCatalogResponse>({ op: "listWorkflows" })`. The client supplies the IPC command and envelope.

Only the client imports Tauri core. Use `notify(run, category)` for native alerts and `openActionsRun(owner, repository, id)` for validated Actions links. The preview and tests use Tauri's mock IPC module. Neither native capability accepts a command name.

If ESLint reports `no-restricted-imports` or `no-restricted-syntax`, replace the raw Tauri access at its source, including inside helpers and re-exports. The checks cover static imports, literal dynamic imports and CommonJS loads, and direct references to Tauri globals. They cannot prove what an arbitrary computed module name resolves to. Review changes to the client and its lint configuration.

Agent Graph Linux runs the same `scripts/quality` command and the isolated bypass and correction fixtures in `node --test scripts/quality.test.mjs`. Run `node --test desktop/test/effects.test.ts` to check Run controls, notifications and Actions links against simulated IPC.

### Baseline and exceptions

At `cf67fd8` on Node 22.24.0, TypeScript 5.9.3 passed. With inline suppressions disabled, ESLint 10.17.0, typescript-eslint 8.76.0 and eslint-plugin-react-hooks 7.1.1 found eight dependency errors, one unused binding in the Step removal code, zero conditional Hook errors and zero explicit uses of `any`. Prettier 3.10.3 found drift only in `Projects.tsx`.

Of the eight dependency findings, five were unsuppressed. The fixes preserve selection changes, timeline scrolling by event sequence, tab persistence, notification grouping and Workspace inspection across Watch frames. Three existing one-line suppressions were reviewed individually.

- Inspector now derives Replay passes from the full cursor.
- WorkflowPicture measures the latest picture with an Effect Event while retaining the reader's viewport.
- The one remaining exception is Inspector's graph layout memo. The Run ID keys the component and its Run Snapshot is frozen. The serialized definition or synthetic Step shape invalidates layout. Depending on the entire Run would lay out every card again on each Watch frame.

At `2fbeff7`, local and simulated Actions checks passed on 43 strict TypeScript, 51 ESLint and 66 Prettier targets. Agent Graph Linux runs the paired violation and correction fixtures through `node --test scripts/quality.test.mjs`. Its existing `node --test desktop/test/*.test.ts` step also runs the React regressions in `effects.test.ts` against a simulated DOM and Tauri IPC boundary. The four regression tests passed ten isolated local runs without retries.

## Offline Developer SDK

Use a trusted, clean checkout on an x86-64 Ubuntu 24.04 compatible [Linux Host](linux.md). Install the GNU Rust 1.100.1 toolchain with rustfmt and Clippy, Python 3.12, Git, curl, tar, xz, pkgconf, GCC, binutils 2.42 and bubblewrap. Use current authenticated APT indexes with the Ubuntu development packages available. Check free space on both the staging and test filesystems. Allow several GiB for staging, another 1.7 GiB per test copy and room for the build outputs.

### Stage and verify

Only preparation needs network access. Run as the service owner without sudo. The script reads committed sources and lockfiles at HEAD and refuses an existing state root. Keep the private staging parent outside the checkout, home and installed state.

```sh
set -eu
df -h /tmp
private=$(mktemp -d /tmp/agent-graph-quality.XXXXXXXX)
state=$private/candidate
scripts/stage-quality-sdk "$state"
sdk=$state/agent-graph/developer-sdk
(cd "$sdk" && sha256sum --quiet -c "$state/sdk.sha256")
```

Staging verifies the Node 22.24.0 distribution, uses its bundled npm and copies the selected Rust toolchain components. It downloads development packages without installing them. Only pkg-config metadata, archiver tools and their required loader libraries supplement the existing GCC bundle. This supports Clippy's native probes. Building and linking the installed desktop still requires the normal Linux development environment.

The preparer checks both public registries and lockfile integrity fields. It uses a fresh home, locked Cargo vendoring and an npm install with lifecycle scripts disabled. Only the new public npm `_cacache` and vendored crates enter the export. Every Developer Step assigned to this export can read it in full. Never add account settings, credentials, grants, logs or personal caches.

Verify in the same shell. These opt-in tests run the real debug service with a new state and configuration directory per case. They copy the staged SDK and fetch the checkout's committed HEAD into disposable projects. They never launch providers or contact an installed service.

```sh
rust=$(rustc --print sysroot)
mkdir "$private/home"
env -i HOME="$private/home" PATH="$rust/bin:/usr/bin:/bin" \
  CARGO_TARGET_DIR="$private/build" AGENT_GRAPH_QUALITY_SDK="$sdk" \
  sh -ec 'cargo fetch --locked --target x86_64-unknown-linux-gnu
          cargo test --offline --locked --test commands quality_sdk:: -- --ignored --nocapture --test-threads=1'
```

Require all five tests to pass. Discard an incomplete candidate. The test service selects `AGENT_GRAPH_DEVELOPER_TOOLS=gcc,sdk` and `AGENT_GRAPH_SDK_LARGE_BUILDS=1`. These are Host settings. Omit the separate Node bundle because system tools precede SDK tools. The [restricted profile](commands.md#offline-sdk-export) keeps the SDK read-only and denies network access even to child processes.

### Command contract

Run `scripts/quality-offline` from the Workspace root in a Developer Command with a 1200-second timeout, `"environment": {"CARGO_TARGET_DIR": "/workspace/target/quality"}` and `"disposableOutputs": ["desktop/node_modules", "target/quality"]`. Reserve those paths for generated files. The locked offline install replaces `desktop/node_modules`. The command copies npm data and Cargo configuration into private scratch, limits Cargo to eight jobs, then executes `scripts/quality`. The source copy and build products stay under `target/quality`. The command does not bundle the frontend.

For an implementation precheck, run `scripts/quality-offline` in a fresh Developer shell before committing. Leave `CARGO_TARGET_DIR` unset. In this sandbox both quality entry points then build in a fresh private source directory under `target/` and remove that directory on normal return, including a failed check. Only the Workflow Command requests the persistent Cargo cache. An interrupted process can leave scratch files behind. Inspect any retained files before removing them. Never clear existing caches or drafts to make cleanup pass.

Keep the Step's filtered stdout, exit code, timeout flag and duration together. Its summary survives sandbox teardown. The detailed `/tmp` file disappears with the Command. A missing tool or failed installation stops with `SETUP`. Preserve the shared command's exit code and inspect its diagnostic classification, since Cargo can return 101 for both setup failures and code findings. Never treat an incomplete report as a pass or retry a setup error as a code fix.

### Refresh and rollback

Keep the input receipt and file hashes alongside the validated export. To reproduce a previous selection, run `scripts/stage-quality-sdk "$private/rebuilt" "$state/inputs.sha256"` with the same Host toolchain and checkout. This requests the recorded APT versions and compares the package, Node archive and lockfile hashes. The npm cache index can contain different timestamps. If versions are unavailable or locks have changed, review the new inputs, stage in another absent directory without the receipt and repeat verification.

For a Host serving multiple projects, [assign the verified export to this project](commands.md#select-an-sdk-per-project) and leave the default SDK in place. Use a fresh named directory on refresh and keep the previous mapping for rollback.

To replace the default export, drain Runs, stop the user service and keep its previous environment settings. Copy only the verified SDK to a new private sibling of the installed `developer-sdk`, verify its hashes again and check ownership and mode 0700. Rename the old export aside, rename the new directory into place, then restart with the verified Host settings. Never overlay a working export or use a symlink. To roll back, stop the service, move the candidate aside, restore the previous directory and environment, then restart. Keep old exports available for [retained Workspace inspection](workspaces.md#ignored-files-and-offline-builds).

### Host verification, 2026-12-18

Tested `6dfca32` on Pop!_OS 24.04 x86-64, Linux 7.2.15-76070215-generic, bubblewrap 0.11.0, GCC 13.3.0, binutils 2.42 and pkgconf 1.8.1. The export used Node 22.24.0, npm 10.9.9, Rust and Cargo 1.100.1, rustfmt 1.11.0 and Clippy 0.1.100. Native metadata included GTK 3.24.41, GLib 2.80.0, WebKitGTK and JavaScriptCore 2.52.6 and Soup 3.4.4.

The 1.7 GiB SDK contained 485 vendored crates and a 35 MiB public npm cache. Restaging from the receipt reproduced both lockfile digests, the Node archive and 66 development package digests. All exported file hashes outside the npm cache request index matched. Both exports passed the four opt-in tests. Reusing an existing state root was refused.

These are individual Command durations with concurrent builds on the Host. They include the offline install when reached and exclude SDK copying and service fingerprinting. Cold starts had no installed modules or Cargo artifacts. Warm reused the same Workspace with fresh scratch and a new install.

| Developer Command | Seconds | Exit | Summary lines |
| --- | ---: | ---: | ---: |
| Clean, cold | 115.233 | 0 | 9 |
| Clean, warm | 15.069 | 0 | 9 |
| Aliased desktop import, cold | 14.882 | 1 | 7 |
| Rust test violation, cold | 107.687 | 101 | 10 |
| Missing clippy-driver | 0.243 | 78 | 1 |

Local and Developer summaries matched after excluding only the fixture commit ID and temporary report path. The clean checkout passed 43 TypeScript, 51 ESLint, 66 Prettier and 73 rustfmt files plus 21 Clippy targets. The desktop fixture reported `desktop/src/Alias.ts:1:1 no-restricted-imports` and directed callers to `invokeOperation` or `useService`. The Rust fixture reported `local-api/tests/fixture.rs:4:5 clippy::bool_assert_comparison` and recommended `assert!`. Removing the violations restored a local pass.

Removing `bin/clippy-driver` in ten additional isolated copies produced ten first-attempt setup stops in 83–192 ms. Each named the missing tool and requested SDK restaging before installation or compilation. Every case rejected SDK writes and TCP socket creation, hid the Host home and synthetic token, and preserved HEAD, clean Git status and an unrelated ignored draft. The service fingerprinted both declared outputs on success and blocked cleanup with the draft present. No case timed out. The installed service and SDK remained unchanged.

## Delivery verification

**Check quality** runs the same offline command before bundling, delivery tests and Review. It requires the reported SHA to be the clean HEAD and a new descendant of the previous candidate (or the starting commit on pass one). All three Commands check HEAD and status again after their work, including on failure.

The Workflow checks the private evidence before the sandbox disappears. A pass needs exit zero, the clean candidate SHA, all five results in order, positive file or target counts and a complete summary matching the saved report. A repair needs a complete prefix, the failing check with its original exit status, a finding and remedy, and the matching pass count. The Workflow sets `AGENT_GRAPH_QUALITY_BATCH=1` so the checker returns up to six sanitized findings from the first failing check together. The verifier requires the batch size to match the reported count up to that limit. The default local report still shows one finding. The wrapper returns 42 only for a verified failure to route the short summary to Astra. This is a Workflow routing code. The shared command still returns the tool's own status. Setup and incomplete results stop the Run. Check the reported prerequisite, restage if necessary and start from a clean checkout. A changed commit or dirty tree also stops the Run, even when a tool failed.

The Run retains the short report. Its scratch path expires at Command teardown. Review changes to the checks, the report contract and the Workflow together. The checks execute candidate code and cannot independently attest to their own integrity.

### Quick regression checks

**Run tests** first runs the delivery and desktop regressions. After they pass, it runs both Rust unit targets. To reproduce with the locked tools and an offline Cargo installation, run

```sh
node --test scripts/delivery.test.mjs desktop/test/*.test.ts
cargo test --offline --locked -p agent-graph-service -p agent-graph-api \
  --lib --bin agent-graph-service --no-fail-fast -- --test-threads=1
```

In the Developer sandbox the Step uses fresh Cargo configuration from the read-only SDK and declares the same fingerprinted `target/quality` directory as Check quality. Only the Run's private Workspace can reuse the build. The command selects the service binary and shared API library explicitly. It leaves integration tests and the separate generated campaigns to Full verification. The service's ordinary parser test runs without its fuzz input mode.

The frozen Command uses Node’s test runner events. Every selected file must report real tests. Unique result rows, per-file totals and the final summary must agree. Empty files, skipped tests, todo cases, cancellations and missing summaries stop execution. A confirmed failure sends at most six file and test names and the rerun command. Passing test logs stay out of repair feedback.

The Rust check compares two nonempty libtest summaries against the individual result rows and Cargo exit. It reads the announced number of rows before any captured failure output and resumes at the failure index. A failed assertion with complete results sends up to six failing names and a rerun command through the existing bounded repair route. Missing, skipped, filtered, incomplete or conflicting results and build or setup errors stop before review. Each later pass checks its own commit afresh.

### Reproduce without live providers or publication

Use a trusted clean commit and the verified SDK above. Keep the dedicated test target directory stable throughout the run. Build once before taking measurements. The tests start the debug service with disposable configuration, use scripted providers, a local bare repository and a loopback GitHub simulator. The opt-in tests copy the SDK and fetch local HEAD into each Project. These cases use the shipped quality, build and quick test Commands without the offline test image. Exercise [Full verification](feature-tests.md#manual-workflow-exercise) separately. No installed state or real grant is required.

```sh
set -eu
export AGENT_GRAPH_QUALITY_SDK="$sdk"
export CARGO_TARGET_DIR="$private/delivery-build"
node --test scripts/delivery.test.mjs
node --test --test-name-pattern delivery-quality scripts/quality.test.mjs
cargo test --offline --locked --test github implement::
cargo test --offline --locked --test github -- --ignored --exact \
  implement::offline_repair_reviews_and_publishes_only_the_checked_fix --nocapture
for i in $(seq 10); do
  cargo test --offline --locked --test github -- --ignored --exact \
    implement::offline_unverifiable_candidate_stops_without_review_or_publication \
    --nocapture >"$private/delivery-$i.log" 2>&1
  grep -q 'test result: ok. 1 passed;' "$private/delivery-$i.log"
done
```

Require six quick tests, one repair test and all ten stop tests, without retries. Each stop test runs four fresh Projects. The scripted implementer runs `scripts/quality-offline` before staging each desktop edit and verifies that no persistent Cargo cache appeared. After correcting the lint error, it introduces a failing API assertion. The simulator requires bounded Rust feedback, no review or publication for the failure, and two reviews on the corrected third commit. The repair test commits both variants from `service/tests/fixtures/delivery-quality.json`. Agent Graph Linux runs that pair through its existing `node --test scripts/quality.test.mjs` step against a disposable copy of the proposed revision. Compare the rule, location, remedy, check counts and statuses. Expect different fixture commit IDs and temporary paths. Hosted checks and the simulator publish no artifacts or releases.

### Quick checks with Rust units on 2026-12-18

On Linux at `6b41436`, two scripted commits in a disposable Run used the real SDK Commands with no offline test image. The simulator failed the first CI check to exercise a second pass. The second commit changed a marker, leaving Rust and desktop sources unchanged. Both passes ran 112 Node tests and 23 Rust units. Elapsed time uses the recorded Attempt timestamps and includes service work such as sandbox setup and output fingerprinting. The interval from Check quality starting to Review starting excludes implementation, the reviews themselves and CI. These are observations from one Run.

| Step | First Command (s) | First elapsed (s) | Second Command (s) | Second elapsed (s) |
| --- | ---: | ---: | ---: | ---: |
| Check quality | 61.295 | 66.087 | 14.456 | 25.592 |
| Build app | 1.995 | 2.819 | 2.176 | 2.967 |
| Run tests | 24.277 | 32.391 | 1.960 | 11.776 |
| Total before Review | 87.567 | 101.297 | 18.592 | 40.335 |

At `2a1d819` the same second pass took 62.343 seconds before Review, including 14.224 seconds of Run tests Command time. A diagnostic repeat without intervening quality took 2.152 seconds. Inserting just Check quality raised it to 14.483 seconds and rebuilt aws-lc-sys, aws-lc-rs, rustls, rustls-webpki, ureq and the service. Cargo tracked changes to `PKG_CONFIG_LIBDIR` in the aws-lc-sys build fingerprint. Both Steps now set it to `/sdk/pkgconfig`. Output ownership and verification are unchanged. Source or dependency changes can still require recompilation.

The repair exercise at `28dad06` stopped first on ESLint. The next commit passed quality and bundle but failed an API assertion in 24.837 seconds of Run tests Command time. The next implementation received the failing test name and focused Cargo command without passing TAP logs. Only the correction reached the two reviewers and simulated publication. Its Run tests Command took 15.050 seconds. Cleanup preserved the unrelated draft.

### Workflow measurements on 2026-12-18

Tested `bad3c2f` with the hash-verified SDK from the Host verification above. The bad commit `6238226` reported `desktop/src/Alias.ts:1:1 no-restricted-imports` and recommended the shared client. The next implementation prompt included the seven-line report. The bad pass had zero reviewer calls and no writes. The corrected commit `15ffc67` passed all five checks, bundled in 5.760 seconds and passed the delivery tests in 1.653 seconds. Both scripted reviewers approved that exact SHA. The simulator recorded one push, one PR and one merge, all for the correction. Workspace inspection and cleanup passed. Total elapsed time was 283.56 seconds, including setup and fingerprint checks.

The local fixture pair took 34.55 seconds. A shallow clone with Actions variables took 39.15 seconds. After omitting the fixture SHA and scratch path, both reports matched the Developer results. The bad example passed TypeScript on 44 files and failed ESLint on 52 files with one finding and exit 1. The correction passed TypeScript on 44 files, ESLint on 52, Prettier on 67, rustfmt on 73 and Clippy on 21 targets. This compares local execution environments. Use the actual Agent Graph Linux run for hosted evidence.

| Developer case | Runs | Command seconds (median, range for repeats) | Wrapper exit | Diagnostic lines |
| --- | ---: | ---: | ---: | ---: |
| Alias violation | 1 | 19.689 | 42 | 7 |
| Correction, cold Rust build | 1 | 156.321 | 0 | 9 |
| SDK missing clippy-driver | 10 | 0.102 (0.072–0.435) | 78 | 1 |
| SIGTERM during ESLint | 10 | 19.427 (18.466–22.121) | 78 | 1 plus shell termination notice |
| Untracked file created during ESLint | 10 | 25.536 (23.775–26.698) | 2 | 1 |
| HEAD moved during ESLint | 10 | 25.953 (19.703–28.643) | 2 | 1 |

An earlier development test stopped after the dirty case. Rebuilding the running test executable concurrently removed the path needed to stage its desktop peer (`service/tests/common/mod.rs`, hard link failed with ENOENT). The changed-HEAD case never started in that test. For the recorded series, the test executable was built once and held at a fixed path. Five independent test processes ran at a time with concurrent builds. All 40 isolated cases stopped on their first pass without review, publication, timeout or retry. The interrupted Command reported the original status 143. The missing-tool Command requested SDK restaging.

### Implementation precheck regression, 2026-12-18

With the original scripts at `670a32e`, the scripted precheck reached a simulated merge but inspection blocked cleanup. Cargo had reused files that predated the Command. The Host could not verify full replacement.

With the verified SDK and the repair fixture based on `9ec301e`, the same Workflow returned `999bcae` for correction with exit 42. Only `635d105` reached both simulated reviewers, publication and merge. Workspace inspection and cleanup succeeded. A separate stop test exercised missing Clippy, interruption, a dirty checkout and a changed HEAD once each. All stopped before review or publication.

All five restricted SDK tests passed. The failed precheck returned 101 and left only the two prepared drafts under `target/`, including the one inside `target/quality/`. The successful cold and warm Commands recorded both output fingerprints and retained the unrelated draft. The Host cleanup rules stayed unchanged.

At `0b03035`, ten independent local command tests each created an untracked file and moved HEAD in separate failing ESLint checks. Each discarded the stale finding, reported a Git setup problem and preserved exit 1.
