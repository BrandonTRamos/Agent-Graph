# Full verification evidence

For restricted execution and the Host acceptance exercise, see [Offline Linux test Command](offline-tests.md).
For desktop checkpoints, keyboard and save fault injection, see [Desktop journeys](desktop-journeys.md).

[Full verification](workflows.md#full-verification) freezes the group names and inventory digest on Run tests. The reserved Developer Command requires the entire reviewed minimum of 731 identities across 14 groups. Implement feature retains independent quick checks and never invokes this suite. The contract performs no publication, model calls or service administration. Discovery itself executes candidate code. Run it only on a trusted revision or inside the isolated test environment.

## Reproduce or update

Use the [locked offline tools](quality.md), a bundled desktop and an unprivileged Linux test environment with no accounts. Use an empty temporary home, private build directories and the [native prerequisites](linux.md). From a clean committed checkout, run for example

```sh
node scripts/feature-tests.mjs --local desktop
node scripts/feature-tests.mjs --local service 'test/github#'
node --test scripts/feature-tests.test.mjs
```

The optional last argument selects whole shards by literal identity substring or SHA-256 prefix. A zero match stops. A failure prints a 16-digit replay prefix for the focused command. Local reports are marked LOCAL. They cannot satisfy a service Attempt. Private evidence is a new mode-0600 JSON file in the temporary directory. Remove it after inspection. In Developer, scratch disappears with the Command. The service retains the bounded summary against the Attempt.

For review, `node scripts/feature-tests.mjs --list` prints the path to a private JSON inventory. An optional comma-separated group list limits discovery. This is the only mode that exports raw registered test **names**, which can be untrusted. It never exports test diagnostics. Compare it to [the reviewed minimum](../scripts/test-inventory.json).

```sh
current=$(node scripts/feature-tests.mjs --list) || exit 1
diff -u scripts/test-inventory.json "$current"
sha256sum "$current"
```

Review the diff before updating. New cases run immediately. To protect them against later removal, include the new inventory and its SHA-256 in the same review. For intentional removals or renames, explain the replacement assertions, update the inventory, update AG_TEST_INVENTORY in [Full verification](../.agent-graph/workflows/full-verification.workflow.json) and start a fresh Run after review. An active Run retains its original digest. Keep AG_TEST_GROUPS in reviewed inventory order. Adding a group also requires a registered adapter and an environment capable of executing it. Discovery must find every minimum identity exactly once.

## Baseline and environments

The baseline at `d8e8927` had 282 service integration cases. Hosted Linux selected 112 from runs, projects, composition, triggers, legacy, approvals and mcp, plus four exact GitHub simulator cases in scripts/check-github. That is 116 of 282. Hosted Linux also ran 15 service binary tests, one API test, desktop, quality, delivery and the Python simulator checks. The in-app Command selected just the delivery file and seven desktop files. #90 adds the service correlation regression and the evidence contract suite.

| Group | Cases | Limit (s) | Discovery and environment |
| --- | ---: | ---: | --- |
| delivery | 76 | 120 | Node test modules outside desktop except quality, including delivery assertions, evidence contracts and the A01–A13 mapping checks. The latter need Python, offline Cargo and Git. |
| desktop | 104 | 120 | Eight Node TypeScript files, including Vite, JSDOM and mocked IPC. Use the locked desktop install. |
| python | 12 | 60 | Python unittest discovery under scripts and service/tests. Three simulator evidence tests and nine workspace_artifacts cleanup tests. |
| quality | 32 | 900 | Node quality tests including imported desktop and Rust registrations. Needs the full offline quality toolchain. |
| api | 3 | 900 | Cargo shared client and replies. The first Rust group covers the offline build for all three Rust groups. |
| service | 353 | 1200 | 67 binary and 286 ordinary integration cases, including redaction, permissions and Workspace isolation. Needs private IPC, loopback, scripted providers, local Git and nested Linux isolation. Includes the full GitHub simulator. |
| decisions | 34 | 1200 | [Fault pairs and per-file coverage](decision-tests.md) with LLVM tools and private copies. |
| fuzz | 99 | 1200 | Four generated and fixed campaigns tied to the candidate SHA. |
| stress | 2 | 900 | Fixed and generated concurrent service schedules, each with three cycles. |
| sdk | 7 | 3600 | Five commands/quality_sdk and two github/implement opt-ins. Requires disposable AGENT_GRAPH_QUALITY_SDK, SDK copies and the same Linux facilities as service. |
| canvas | 1 | 300 | scripts/canvas_interactions.mjs, Firefox Marionette with private profile and loopback preview. |
| installed | 1 | 900 | scripts/smoke.sh, staged release binaries, test client, WebKitWebDriver, Xvfb, private bus, installed service and scripted Watch. |
| visual | 6 | 180 | [Installed WebKitGTK comparisons](visual-tests.md), one ordered session with independently pinned PNGs, DOM checks and retained failure crops. |
| benchmark | 1 | 300 | [Installed benchmark](desktop-benchmark.md), with exclusive measurement time and verification of raw counters, workload and budgets. |

Limits are ceilings per invocation, including discovery. An outer Command may stop sooner. The SDK and installed suites require a proven isolated environment before Workflow execution. Run SDK tests serially. The two SDK delivery cases use the ordinary quality, bundle, delivery, desktop and Rust unit checks. Never supply Host accounts or fall back to Full access. The local runner supplies no containment for untrusted code. It bounds each process to 4 MiB combined output, kills the process group on timeout or interruption, and removes per-group scratch. The Host owns detached-process cleanup, network isolation, SDK integrity and disposal of candidate build outputs.

- Node 22.24.0 has no list mode. Tracked `.test` and `.spec` modules with JS or TS suffixes are imported separately with a registration-only node:test hook. This expands computed names and imported helpers. Execution uses the real Node test runner in a separate process per file and checks file and final summaries. Use named top-level tests. Unsupported DSLs, ambiguous duplicates, missing file summaries, skip, todo and cancellations stop. Python uses the same unittest loader in two processes. Assertions and exceptions raised in a test body count as failures. Discovery, fixture and cleanup errors, missing imports, OS errors, memory exhaustion and subprocess errors stop as incomplete evidence.
- Cargo metadata and locked, offline, all-feature test artifacts identify each binary. The runner lists tests and ignores with libtest and lists doctests via Cargo. The API library and replies share the api group. At this revision the doctests, MCP binary and both desktop binaries contain no tests. New tests there join api or service. Only exact offline names run. An unknown ignored case stops. The seven SDK cases run explicitly with `--ignored --exact`. The five quality cases cover cold/warm success, ESLint, Clippy, missing tools and cleanup. The two delivery cases cover repair and invalid evidence. Ordinary counterparts include commands#host_sdk_builds_offline_with_dependencies_without_home_or_host_cache, the quality group and github#implement route tests. These counterparts never excuse missing SDK results.
- Four ignored agent tests alone require account access. live_readiness corresponds to readiness_separates_installation_account_and_exact_model_efforts, live_codex to tools_only_touch_private_workspace_and_resume_is_explicit, live_claude to claude_controls and live_agy to agy_controls. Offline scripted CLIs cannot verify live subscriptions.
- Installed and canvas scripts each expose one assertion suite with an ordered checkpoint list and a terminal completion marker. The Firefox screenshot generator produces design references without comparison. The visual group compares separate installed references. The reboot script requires a separately installed disposable VM and a real reboot. Neither is a substitute for the automated assertions below.

## Linux acceptance map

The table assigns checks to [A01–A13](acceptance.md). Live results remain separate. Names before # identify Rust integration targets in service. Python functions are part of installed unless otherwise indicated.

| ID | Offline assertion and environment | Coverage boundary |
| --- | --- | --- |
| A01 | command_steps.disconnected_implementation reconnects after a private writer finishes and compares MCP and desktop history. | Partial. A shell substitutes for paid implementation. |
| A02 | The visual group checks the gallery editor. mcp_smoke.check_mcp compares saved definitions across clients. mcp#validation_requires_authoring_and_identifies_bad_references_without_writing rejects invalid edits. | Full offline |
| A03 | repair#duplicate_exports_require_a_passing_rebuild_and_two_new_approvals requires a corrected commit and fresh verdicts. | Partial. Scripted provider decisions. |
| A04 | github#delivery::issue_to_pr_retests_and_reviews_a_ci_fix_then_verifies_only_the_merge and github#merge_refuses_stale_unknown_pending_failed_and_unreviewed_revisions check merge and deployment identity. | Partial. Real GitHub writes and deployments are live only. |
| A05 | The visual group checks both reviewer actions. reviews#moving_candidate_during_review_blocks_approval_and_new_head_needs_fresh_sessions and review_inspector.exercise_reviews check stale verdicts and individual evidence. | Full offline review rules |
| A06 | The visual group checks the Loop return rail. composition#inline_loop_repeats_by_route_and_fallback_then_later_steps_read_the_final_pass and composition#inline_loop_limit_pauses_for_extension_fails_or_takes_its_fallback check results and exhaustion. | Full offline |
| A07 | The visual group checks the pending decision and keyboard focus. approvals#approval_tracks_execution_across_file_edits_and_uses_only_the_reviewed_snapshot and composition#a_body_gate_asks_on_every_pass_under_one_execution_review check snapshot and decision scope. | Full offline |
| A08 | commands#developer_compiles_tests_and_commits_privately_with_no_network_or_delivery_secrets and approvals#independent_grants_scope_reads_controls_and_decisions_to_a_workflow check sandbox and grant boundaries. | Full offline on a sandbox-capable Linux guest |
| A09 | recovery#lost_write_response_reuses_confirmed_result_even_after_second_crash and scripts#restart_after_accepted_write_only_checks_status_and_pauses_on_wrong_revision check reconciliation. | Partial. VM reboot and systemd linger are live only. |
| A10 | agents#writers::restart_retains_interrupted_writer_and_retries_only_unfinished_work and runs#parallel::cap_and_join_survive_restarts_and_reverse_completion check isolation, restart and concurrency. | Full offline |
| A11 | triggers#incoming_triggers_obey_every_policy_while_a_matching_run_awaits_approval and github#repository_trigger_obeys_every_policy_while_a_matching_run_awaits_approval exercise overlap. | Full offline with simulated repository events |
| A12 | The visual group checks the large graph, failed assertion and Replay. The installed benchmark verifies event delivery and Replay on a 500-Step graph. monitor.exercise_terminal and replay.exercise_replay check failure text, historical visibility and reconnect. | Full offline with scripted Watch |
| A13 | github#a_rate_limited_write_waits_for_reset_and_renews_the_gate, github#github_read_pauses_for_sign_in_then_observes_server_reset and replay.notifications exercise recovery and alerts. | Partial. Provider accounts and graphical notification shell are live only. |

## Functional service and delivery (#93)

The [executable A01–A13 map](../scripts/acceptance.test.mjs) checks the reviewed minimum once per scenario in the delivery group. Each Rust name without a group prefix denotes a service integration test. Other entries name the owning group and exact identity. These checks detect a missing mapping or a dropped pin. They do not count a mapped test as executed. Discovery, per-case results and full group reconciliation still have to pass in the [common runner](../scripts/feature-tests.mjs). The table above records which journeys also need the installed desktop and which parts remain live only.

Use a clean committed checkout with the [offline Linux test environment](offline-tests.md), including its read-only project SDK. For focused local diagnosis run the following from the repository root. The SDK group copies the export to disposable state and can take much longer than the ordinary service group.

```sh
node scripts/feature-tests.mjs --local delivery scripts/acceptance.test.mjs
node scripts/feature-tests.mjs --local service
node scripts/feature-tests.mjs --local decisions fault/service-
node scripts/feature-tests.mjs --local sdk
```

- Service starts actual candidate processes and controls disposable Projects through the desktop socket, Watch and the stdio MCP adapter. The editor race starts two saves from one revision, rejects a retired subworkflow without changing the winning file, and compares the old and new Runs after a clock-controlled restart. The same false input must select different routes, skip the opposite Step and retain each Snapshot. The legacy store fixture checks the complete pre-upgrade event prefix and exact retirement events, then restarts at a new Wait deadline and requires unchanged old Runs and events. The Trigger matrix covers six sources times four policies against a pending start decision. A stale decision cannot release a new Attempt.
- Each fault runs alone in a disposable copy. The route probe inverts equality, the stale probe bypasses the final checkout comparison, and the duplicate probe ignores an existing GitHub write intent. Each exact integration case must fail an assertion and then pass on restored source. Use `fault/service-route`, `fault/service-stale` or `fault/service-duplicate` to replay one pair.
- Git objects and private branches are real. Providers are scripted. GitHub, CI, deployment and write receipts are simulated over loopback. A held issue creation reply permits an exact crash after acceptance. A second restart checks the same completed history and exactly one POST. A failed Linux check requires both reviewers on the next tested head. Cleanup must leave an unrelated draft in the registered checkout untouched. The four #75 hosted decisions run under their original names without changing hosted selection.
- **Open ownership gap (#66).** After the local push, another actor can open an exactly matching PR. The service currently adopts simulated PR 8 without opening it. The characterization stops at publication and permits no merge request. The separate lost-response path recovers PR 7 that this Run opened. #66 should change the first expectation to refusal while preserving the second.
- The four paid account cases stay outside the offline plan. A08 pins their scripted counterparts. The [SDK delivery exercise](quality.md#delivery-verification) uses the same Commands as Implement feature. The outer Workflow, Host teardown, real account behavior, OS reboot and actual publication are outside this local evidence.

### Measurements

Local Linux results on a shared Host with competing builds. The fault pairs and SDK group used the pinned Linux image and SDK in disposable bubblewrap namespaces with loopback only. The SDK run had a six-CPU quota, 32 GiB memory limit, 2,048-task cap, four outer Cargo jobs and private disk scratch. These direct diagnostics did not exercise the outer Command’s syscall filter or tmpfs limit. They are local runner measurements, separate from the outer service Command. No customer account or live publication was involved.

| Revision | Selection | Passed | Seconds |
| --- | --- | ---: | ---: |
| `6357119` | Three isolated service fault pairs, fresh Cargo target | 3/3 | 103.842 |
| `17a97cc` | Service with cached build | 296/296 | 441.991 |
| `17a97cc` | Delivery and Python | 54/54 and 12/12 | 24.498 and 4.365 |
| `8a0f7fe` | Service after the second legacy restart and #96 integration | 296/296 | 284.714 |
| `8a0f7fe` | Delivery with stress contract | 55/55 | 15.848 |
| `17a97cc` | SDK, including fresh workspace test build and nested cold and warm verification | 7/7 | 758.201 |
| `2728ab3` | Service after #94 integration, cached build | 300/300 | 371.022 |
| `2728ab3` | Delivery including the 13 mapping checks | 56/56 | 16.299 |

Discovery on the combined branch matched all 636 reviewed identities byte-for-byte. The SDK and fault measurements precede the parallel integrations. They do not certify the combined revision.

### Large dependency tree regression

The five-second helper could expire during a single post-merge request before any Watch subscription to the restarted service. An isolated verifier compares 5,804 files to the SDK tarball, with up to 45 seconds allowed by the service and no intermediate reply. Under contention on one logical CPU, the original test timed out in `request` after 9.26 seconds of total test time. The blocked clean reply took 7.96 seconds, the subsequent inspection completed at 16.50 seconds and Watch observed cleanup at 32.65 seconds from the first request in an instrumented run. The original #90 result alone cannot identify its exact stalled operation.

Only these three slow operations share a single 90-second deadline. No frame resets it. The general five-second helper and product timeouts are unchanged. The test still requires unmerged work to be blocked, an extra ignored note to survive, successful verification after its removal, automatic cleanup after restart and the original checkout to remain. With the same one-CPU contention the committed helper passed in 53.03 seconds. To reproduce on a disposable Linux worker, use a permitted logical CPU and the locked test binary:

```sh
cpu=21
cargo test --offline --locked --test commands --no-run
taskset -c "$cpu" timeout 50s yes >/dev/null &
load=$!
trap 'kill "$load" 2>/dev/null || true' EXIT
taskset -c "$cpu" cargo test --offline --locked --test commands -- --exact sandbox_verifies_large_npm_trees_and_sweeps_only_after_merge
```

## Command interface for suite authors

The embedded launcher runs `scripts/offline/run.sh`, which invokes `node scripts/feature-tests.mjs --isolated` in a new namespace. Use Node 22.24.0. Provide AG_HEAD from the read-only Read commit Step and AG_TEST_GROUPS and AG_TEST_INVENTORY from the frozen definition. With `resolveEnvironment` enabled, the literal `AG_TEST_CONTEXT=service-v1` asks the service to substitute a JSON object with the root Snapshot's Workflow revision, Run ID, current Iteration and Attempt numbers and Step ID. Full verification uses the top-level test Step, with Iteration 1 for this non-loop Command. Compare the root Run and Attempt in history. Retry increments the Attempt and creates fresh scratch and a new nonce. The value grants no authority.

1. Register a group's time ceiling and adapter in [suites.mjs](../scripts/feature-tests/suites.mjs). Each call to `discover(group, command)` returns shards. Each shard has nonempty unique string `ids` and an async `run(command)` returning one `[id, status]` per case. The statuses are passed, failed, skipped and ignored. The optional third discovery argument is the candidate head. Keep generated case names deterministic and include any replay seed in the identity. Use the same names for discovery and execution.
2. Use `await command(argv, allowedExitCodes = [0], cwd, limitMs)` for bounded subprocesses. The optional final limit shortens the group's remaining budget for this process. It returns stdout privately. Do not print raw output. Parse a positive terminal result and assert counts. For a confirmed failure allow exit 1 or libtest's 101 and return failed rows. Throw on setup, ambiguity or malformed results. Script completion markers alone certify only the listed positive paths. Exit without a trusted negative result stops for inspection.
3. The CLI compares each shard before combining it. It hashes identities, saves the report once and re-reads it. [verify](../scripts/feature-tests/contract.mjs) takes a caller-owned `{context, nonce, expected, required}` and the exact compact JSON report string. For fuzz, also pass the caller's checked campaigns, including completed counts and timings. Context includes the candidate head. Nonce is a fresh UUID. Required is the ordered frozen group list. Expected maps each started group to its discovered SHA-256 identities. Never derive these inputs from the submitted report. Compare every group and all six identity sets. Duplicate keys or rows, skips, ignores, incomplete summaries, conflicts, mismatched bindings and interrupted processes cannot pass.
4. Only exit 0 with a verified complete report means success. Exit 42 means complete evidence of product failure. Use the REPAIR lines for focused local reproduction. No agent receives the report. Exit 78 means setup or invalid evidence. Any other exit, timeout, missing report or signal must stop. Require the Verified SHA-256 to match the private file in the same Command, before sandbox teardown. Check the recorded context, frozen group set, successful clean-checkout guards and the exact Command exit. Never accept a LOCAL or list result. Keep successful group summaries in Run history.

The runner checks clean Git status including untracked files and the reported SHA before testing and after each batch even on errors. These checks cannot see transient edits restored between observations or all ignored or hidden files. The frozen group set and inventory digest catch accidental removals. Candidate code can still change discovery, tests, assertions, tools and the runner together. A fresh nonce detects accidental reuse. Candidate code can still fabricate results. Review those changes against the exact commit. No report proves its own integrity or establishes the isolation boundary.

## Manual Workflow exercise

See the [Linux qualification record](qualification/README.md) for both complete Runs, per-group timings, resource measurements, negative controls and the independent ten-trial series.

After Read commit and human approval, Run tests builds a fresh locked frontend in its private clone. The groups run in table order. Desktop and Python run concurrently with separate scratch and settle before the next group. The service, shared API and SDK use one test build. SDK cases run serially. The first graphical group triggers one native release build and one automation build with a combined 1,200-second limit. No other suite runs during benchmark. The whole Command has 14,400 seconds, with [Host resource limits](offline-tests.md#command-contract-for-integration). No build products cross the namespace boundary.

The Attempt streams START and completion counts. Only the second verification of the saved report can return 0 or 42. A failed batch must include complete results for every started group and explicitly name the remaining suffix as NOT RUN. The launcher checks the clean private clone and original Workspace on both sides of the run. The launcher looks up reviewed identities in the frozen minimum and uses a hash selector for new assertions. Run history retains the verified digest, group counts, durations, seeds and any visual comparison. Setup, cancellation, invalid evidence and unsupported exits stop without a review or repair call.

For day-to-day use, [start the Workflow in the app](workflows.md#full-verification). For isolated acceptance, use a trusted committed checkout on a disposable Linux Host with the [reviewed image, pin and SDK](offline-tests.md). Run one exercise at a time. The harness creates a disposable service, registers a private clone of HEAD, loads the shipped Project Workflow, starts it with empty inputs, approves its decisions, watches the result and reconnects to compare saved evidence. No provider sessions or publication grants are needed.

```sh
cargo build --offline --locked -p agent-graph-service
PROBE_ONLY=manual python3 -IB scripts/offline/acceptance.py \
  "${CARGO_TARGET_DIR:-target}/debug/agent-graph-service" "$sdk" "$image" "$pin"
```

- `manual` requires a verified pass of the real suite on the original commit. The harness allows 15,000 seconds for setup, the Command and teardown.
- `manual-change` starts with the same full pass, then checks a new broken commit, two damaged disposable inputs and a later Workflow edit against saved history. It requires an extra private copy of the Linux image.
- `manual-failure` commits a failing delivery assertion in the clone, requires exit 42, a replay command and 13 unexecuted groups.
- `manual-matrix` substitutes controlled reports only in the clone. Each group fails independently. Retry must produce a new proof on the same commit. Missing, skipped, stale, duplicate, malformed, interrupted, dirty and moved results must stop without a verified digest. A complete controlled report checks success routing. These protocol fixtures cannot qualify a revision.
- The [fast delivery simulations](quality.md#delivery-verification) separately exercise bounded repair, review, CI, four-pass exhaustion and simulated publication without an offline test image.

### Manual Workflow checks

At `d309f44`, 24 controlled Attempts exercised all 14 group failures, a retry on the same revision, eight invalid results and one complete synthetic report. The retry produced distinct evidence. Watch progress matched stored output, and reconnect preserved the result. At `2a1d819`, a real additional failing assertion in disposable commit `2e48964` stopped delivery at 74/75 in 10.204 seconds of suite time and 23.181 seconds of Command time. The Attempt retained a replay selector and 13 NOT RUN records. Neither exercise establishes a real full-suite pass.

### Historical measurements before the Workflow split

These observations describe the superseded automatic delivery exercise. They do not qualify Full verification.

The external matrix at `9863424` took 398.53 seconds on the shared Linux worker with image and SDK receipt `e2a67c5faee55ab77698063cc9442c7a82fcf82938d0ebc276d8083f4bc4550c`. It exercised 28 reserved Commands. Four batches of four failures covered all 14 groups with two extra delivery failures to exhaust the Loop. Missing, skipped, stale, duplicate, malformed, interrupted, dirty and moved candidates each stopped in one pass. None of those Runs reached a reviewer or wrote to the simulator. The final Run recorded four distinct heads. Its Command times were 8.646, 9.346, 11.337 and 8.752 seconds. The repair feedback was 177 bytes. Only the third and fourth commits published to the simulated PR. Those costs include image checks but use controlled suite results.

The final inventory added a duplicate-minimum regression. In a disposable clone of the implementation at `c374f8c` with only the external lifecycle harness differing, discovery matched all 660 identities byte for byte in 8.786 seconds. Delivery passed 73/73 in 11.577 seconds, desktop 96/96 in 4.678 seconds and the six fast simulated Workflow tests passed in 30.80 seconds. The separate Firefox journey on the same inventory passed in 15.486 seconds.

A separate service exercise used the unmodified launcher, runner and inventory from `c374f8c` with one additional failing Node assertion in disposable commit `76aa08e`. It took 21.084 seconds, including 9.616 seconds for delivery. The Attempt returned 42 with 73/74, a focused replay selector and 13 NOT RUN records. No native release build started. This checks the actual failure path. Full successful runs, cold and warm budgets and repeated benchmark qualification belong to #101.

The lifecycle check used the same reserved Command as the former delivery exercise. The first exercise stalled because the fixture's private readiness text never reached Watch. Emitting the supported START record after acquiring the marker lock fixed the exercise. The rerun rejected missing results in 7.073 seconds, passed 12/12 Python checks in 15.074 seconds including setup, verified concurrent endpoints, cancellation, restart and draft retention, and rejected a missing SDK component in 7.303 seconds.

## Local verification for #90

On Linux at `39e7c54`, two complete discovery runs with cached tools took 2.50 and 2.34 seconds. Each matched the reviewed 459 entries byte-for-byte. The standalone quality gate passed all five checks in 12.41 seconds. The service validated the shipped Workflow in disposable state.

| Local group | Passed | Seconds |
| --- | ---: | ---: |
| delivery, including 17 contract tests | 30/30 | 5.79 |
| desktop, first and repeat in this checkout | 87/87 | 3.82, 3.70 |
| python | 12/12 | 2.47 |
| api | 1/1 | 1.35 |
| service | 287/287 | 176.21 |
| canvas, disposable clone and loopback-only network namespace | 1/1 | 12.76 |
| quality, earlier revision `4b6693c` in a disposable clone | 32/32 | 211.14 |

At `4b6693c`, service returned 42 with 286/287 passed in 224.26 seconds while quality ran concurrently. Replay prefix `62d1ab8230ec9f7f` identified commands#sandbox_verifies_large_npm_trees_and_sweeps_only_after_merge. The test passed alone in 6.83 seconds. That report did not establish the underlying cause. The #90 runner selected one Commands worker to reduce contention. See the [later reproduction and scoped deadline](#large-dependency-tree-regression). The full service measurement above used that change with the original assertions and deadlines.

These are separate local observations with populated caches. The SDK, installed smoke and benchmark groups were inventoried only. No cold Host, complete Workflow pass, live provider or external publication is claimed.

## Critical decisions (#92)

The [decision tests](decision-tests.md) add seven desktop cases, two API cases, six service binary cases and five delivery guard cases to the #90 baseline. The separate `decisions` group runs 24 isolated fault pairs and two coverage checks with a shared 1,200 second limit. It requires the offline Rust toolchain with matching LLVM tools, desktop dependencies, native build prerequisites and the scripted review environment. See the linked instructions for exact replay commands, supported instrumentation, branch inventory and measurements.

## Bounded Workflow fuzzing (#95)

Run `node scripts/feature-tests.mjs --local fuzz` on a clean candidate. Select a target with a final argument such as `/graph/`. The unfiltered runner selects all four targets. The group uses the locked service test binary, built once with offline Cargo, and Node 22.24.0's TypeScript support. It requires no installed daemon, network, provider binary or credential.

| Target | Permanent | Generated minimum | Independent checks |
| --- | ---: | ---: | --- |
| graph | 7 | 16 | Extend the editor's two-arm fixture with a typed join, a variable path, an edit and its inverse. Assert reachability, intact readers, cycle rejection and exact execution order in two fresh Runs. Compare Run Snapshots, saved and reloaded definitions, resolved outputs and Replay prefixes. |
| input | 14 | 16 | Damage the serialized JSON or change graph structure, reference syntax, field type or predicate. Compare JS and Rust parsing. Require validation and save to agree with the case, including unchanged original bytes, revision and directory after rejection. |
| replay | 4 | 16 | Rebuild every ordered prefix of synthetic Watch history with the desktop Recorder. Include identical timestamps, restricted events and events for unknown Steps. Check Attempt, completion, output, route and end visibility and immutability. |
| provider | 10 | 16 | Compare JSON parsing and check the Rust Claude result-frame parser and provider action schema on valid and malformed frames. No tool dispatch or session. |

The [permanent corpus](../scripts/fuzz/corpus.json) stores bounded numeric recipes. Each row selects a variant, extra Steps or items (0–12), text length (0–65,536 UTF-16 units) and nesting (0–6). Values include empty strings, multilingual text, NUL, arrays, nulls and the largest safe JS integer. The [generator](../scripts/fuzz/cases.mjs) derives each slot from SHA-256 of version, full candidate SHA, target and index. A new commit changes the inputs. Inventory pins the permanent recipes and versioned slot names. Execution hashes those identities with `@` and the seed. The private report records the seed, version, counts, time and failures per target. Keep raw input and service output out of the summary.

The Rust bridge runs in a fresh temporary home and Project with in-memory storage, dispatches service operations directly and observes Watch, including equal-time events. The generated Workflows contain only Data Steps. These checks exercise public operation semantics without testing IPC, real provider sessions or desktop rendering. Developer isolation still belongs to the Host.

- Allow 1,200 seconds including compilation. Each target has 60 seconds, a 128 MiB Node old-space limit, a 1 GiB per-process virtual memory limit and a file size limit of 8,192 shell blocks. Each Rust observation gets three seconds and at most 2 MiB per output stream. The runner's 4 MiB output ceiling still applies. At most 32 generated cases per target are accepted. Empty or incomplete plans, missing properties, crashes, timeouts and inconsistent evidence stop with 78.
- On an assertion failure, try up to ten reductions per case, keeping the variant and failed property. Save the original recipe, smallest witnessed recipe and focused command. A reduction error keeps the best known example. A complete failing campaign returns 42. Replay the emitted example on the faulty and corrected checkouts, for example `node scripts/fuzz/replay.mjs v1 graph 0-0-0-0`. The focused command returns 1 for a reproduced failure, 0 for a pass and 78 for incomplete evidence. It cannot qualify a candidate. Add the corrected case to the corpus, review the new identities and update the inventory and Workflow digest. Bump the generator version when changing recipe semantics.
- Run `node scripts/fuzz/sensitivity.mjs` for the separate offline mutation exercise. It creates a private local clone with its own Cargo target, checks two bad commits and their corrections, then requires setup stops for an empty corpus, zero generated cases and a stalled target. It removes the clone and build on exit.

At `10b6964`, the local Linux mutation exercise took 134.16 seconds, including a fresh offline build. Removing the inserted Step's default route failed reachability (`graph 0-4-16-2`). Accepting a string reference for an integer field failed validation (`input 0-5-8-2`). Each reduced to `0-0-0-0` within its target, returned 42 and replayed with exit 1. Both corrected replays and target campaigns passed. Empty corpus, zero generated cases and a timed-out worker each returned 78. The permanent corpus includes both original cases and both reductions.

On the same revision, 97/97 cases passed in 132.424 seconds with a fresh private Cargo target and 6.929 seconds on repeat. Both used four build jobs and populated offline dependency caches under concurrent local load. The two reduced examples bring the reviewed count to 99. The six delivery guard tests and single service bridge registration are additional to the original #90 baseline.

## Permissions, redaction and Workspace isolation (#94)

The reviewed minimum adds four service cases, two desktop cases, one delivery case and two [decision probes](decision-tests.md). All run through the existing adapters. In the [disposable offline environment](offline-tests.md), reproduce the relevant shards from a clean checkout with a bundled desktop and configured offline tools.

```sh
node scripts/feature-tests.mjs --local service 'test/approvals#'
node scripts/feature-tests.mjs --local service 'test/mcp#'
node scripts/feature-tests.mjs --local service 'test/commands#'
node scripts/feature-tests.mjs --local desktop
node scripts/feature-tests.mjs --local delivery feature-tests.test.mjs
node scripts/feature-tests.mjs --local decisions fault/boundary-
```

- **A07 and A08** use the approvals and MCP cases for Observe, Operate, Override, revocation, all three Trust Levels, revision changes, gates and Full access. The new MCP case lets Operate pause a Run, denies its override, then accepts the same override from a supervisor. The forged merge reaches the result after restart. Cleanup still refuses the unmerged commit.
- **A08 and A10** use two registered Projects on one service. A writer stays active while the other Project builds and reads a socket probe. Developer and Read-only descendants must read their own files, receive kernel denials for IPv4, IPv6 and Unix sockets, and lack Host credentials and access to the other Project. Only the writer may use its selected SDK and write private metadata. The existing kernel-denial case checks that loss of enforcement blocks launch. Cancellation and failure preserve drafts. Local fast-forward and the existing broker simulator cover successful merges.
- **A12 and A13** follow a synthetic credential longer than one pipe read, a multiline credential on stderr and ordinary diagnostics through Watch, repair data, restart and MCP. Desktop tests apply changed visibility to Replay, a notification list, its accessible labels and a toast. Mocked native IPC receives only the Run and category. The installed smoke suite separately exercises the private notification daemon. A temporary failing test puts synthetic data in its name, logs and nested assertion values. The delivery case requires a hashed replay command, scans the report and summary, then requires a clean pass without repair.

The two fault pairs alter private copies only. One ignores changed Attempt visibility. One misreports an ignored draft as generated after a merge. The latter checks the refused deletion and both retained files before asserting the classification. Each pair requires the named assertion failure and a corrected pass. Neither uses real credentials, a remote merge or a model. These are focused regressions for known marker formats and authorization transitions. They cannot prove arbitrary text is free of secrets.

At `cffc726`, the reserved Developer probe ran the six focused local commands above in a private Linux namespace against the clean commit. Command duration was 319.096 seconds, including dependency setup, bundling, the fault exercise and exact inventory comparison. These local reports cannot qualify a delivery Attempt.

| Selection | Passed | Seconds |
| --- | ---: | ---: |
| Approvals, including cold offline workspace test build | 14/14 | 134.350 |
| MCP, warm Cargo target | 15/15 | 2.742 |
| Commands, warm Cargo target | 41/41 | 68.203 |
| Desktop | 96/96 | 4.815 |
| Delivery evidence contract | 23/23 | 8.805 |
| Visibility and cleanup fault pairs, separate cold build | 2/2 | 73.754 |

A separate disposable commit in that probe bypassed Attempt visibility. The evidence shard returned 42 with two failures in 1.499 seconds and replay ID `f24a1cfa46104efe`. The summary and verified report contained none of the planted values. Restoring the original source passed 4/4 in 1.779 seconds. The cleanup pair required the wrong classification to fail after the retention assertions and the restored code to pass. At `f5744c9`, after merging the stress suite, full local discovery matched all 618 reviewed identities in 195.267 seconds and the service validated the combined Workflow.


## Concurrent service stress (#96)

Run `node scripts/feature-tests.mjs --local stress` on a clean Linux candidate with the offline Rust toolchain, Python 3.12, websockets 10.4 and private IPC. Append `fixed` or `generated` for one schedule. The [adapter](../scripts/feature-tests/stress.mjs) builds the actual debug service with two jobs and reuses it across both schedules. The [worker](../scripts/stress/run.py) stages a disposable desktop peer, two local Git Projects and a private socket in each schedule. It uses the controlled service clock and the external write simulator from the recovery tests. No model, network account, real publication or installed service is involved. Run separately from desktop benchmarks.

- Each schedule executes three cycles against one history. Fixed cycles queue, approve, edit and start Parallel Branches in that order and cancel the left writer. Generated cycles rotate the first operation using the first byte of the full candidate SHA and cycle number. SHA-256 of seed, zero-based cycle and operation ranks the remainder and selects the cancellation target. This replays the barriers, leaving either contender free to win. Re-run on the reported revision. To try an old seed against a corrected debug binary, run `python3 -IB scripts/stress/run.py "${CARGO_TARGET_DIR:-target}/debug/agent-graph-service" SEED`. The standalone diagnostic cannot qualify a candidate.
- Open both client sockets before releasing paired requests and send both before consuming either response. Require exactly one accepted approval, independent completion and one persisted edit. Two distinct external requests remain outstanding across both contests. Require five running Runs together, two of three Parallel Branches active, refill only after completion, and the correct join and retry fallback after one retry. Hold a Watch client with a one-frame queue across at least 21 events. Wait for visible cancellation before acknowledging that write. Drain and compare against a fresh Watch. Kill the service with the other write unacknowledged and a matching Trigger queued.
- Advance the clock by one second on restart. Require verification of the original write key and exact output, no new write, and exactly one queued start after its predecessor succeeds. Restart at three seconds, compare full and incremental history, and require at least 45 ordered events per cycle. The cancelled Run must remain unchanged. After each cycle start and cancel three waves of six simultaneous Wait samples without restarting. Require 36 additional events. The group covers 150 Runs, at least 486 events and 12 restarts. Both schedules must complete all 161 checks each. Incomplete evidence, serialized work or a missed minimum stops with 78. A complete failed assertion returns 42.
- Allow 900 seconds for the group including build, 60 seconds per worker process, 45 seconds for its async exercise, five seconds per external request arrival and three seconds for settling. At checkpoints sample Linux process counters, service RSS and file descriptors, and logical bytes in the disposable tree excluding the two staged binaries. Sampled peaks must stay within 16 processes, 64 descriptors, 128 MiB RSS and 2 MiB scratch. Budget SQLite history and journals separately at 4 MiB and retained private Workspaces at 8 MiB. These are sampled ceilings. The outer Command enforces hard resource limits.
- Require the service alone and stable descriptor counts in successive samples 25 ms apart. After churn compare with both initial and same-process pre-wave baselines. Allow no extra descriptors, 16 MiB for allocator and cache growth and 4 KiB scratch growth. Reap the service and require zero remaining descendants. Private evidence includes each trace, seed, timing, overlap, event counts, measurements and replay command. In isolated summaries peak and settled values are RSS bytes, descriptors, processes, scratch bytes, history bytes and Workspace bytes in that order.
- Run `python3 -IB scripts/stress/sensitivity.py` for the separate mutation exercise. In a temporary clone it drops one event from the slow consumer per cycle and requires a verified repair verdict for those three mismatches. It restores the worker in a new commit and requires a verified pass. By default this builds in a fresh temporary target. Set STRESS_PRIVATE_TARGET only to a dedicated disposable target to reuse dependency artifacts.

At `1d263f8` on a shared Linux Host, ten consecutive independent local group invocations passed both schedules without retries. Each used fresh service state and a warm private Cargo target. Across 60 cycles the suite observed 1,500 Runs, 4,860 events, 120 restarts and zero orphaned processes. Elapsed times ranged from 18.307 to 31.392 seconds with a 25.749 second median. Sampled RSS reached 28.52 MiB and settled at or below 26.17 MiB. Peak descriptors, processes and settled descriptors were 15, 2 and 10, respectively. The initial offline service build on base `6a6b4b2` took 136 seconds with two jobs. The standalone mutation exercise used a private copy of the warm target. The dropped event returned 42 in 33.920 seconds and the correction returned 0 in 12.232 seconds.

The real isolated Command on disposable fixture `e8d41da` recorded both schedules and a verified digest in 9.801 seconds of suite time and 24.362 seconds of Command time. That fixture selected only stress and staged the prebuilt debug binary from this branch in place of the Cargo build. It verifies the isolated worker, reporting and readback. Full cold compilation and Full verification remain integration checks.
