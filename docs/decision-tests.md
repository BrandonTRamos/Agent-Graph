# Critical decisions in Full verification

The [candidate runner](feature-tests.md) discovers the ordinary API, service and desktop tests. The separate `decisions` group verifies that changing the answer breaks the named test and checks the coverage of the unmodified candidate. Its 26 shards have a shared 1,200 second ceiling. They are pinned in the same inventory as the ordinary groups.

## Reproduce

Use a trusted clean revision in the disposable Linux test environment with the [locked dependencies](quality.md), native build tools, and enough executable temporary storage for separate Cargo targets and source copies. Use the Rust 1.100.1 distribution's matching `llvm-tools-preview`. Stage `llvm-cov`, `llvm-profdata` and their runtime libraries in the offline toolchain, with both commands on PATH. Missing tools stop certification. The scripted Review fixture needs private Unix sockets, Git and Linux sandbox support. No account, network install, provider subscription or GitHub write is used.

```sh
node scripts/feature-tests.mjs --local desktop
node scripts/feature-tests.mjs --local api
node scripts/feature-tests.mjs --local service 'bin/agent-graph-service'
node scripts/feature-tests.mjs --local service 'test/reviews#'
node scripts/feature-tests.mjs --local decisions
node scripts/feature-tests.mjs --local decisions fault/approval
node scripts/feature-tests.mjs --local decisions coverage/desktop
node scripts/feature-tests.mjs --local decisions coverage/rust
```

For another single fault, replace `approval` with the first column below. The [probe list](../scripts/feature-tests/decisions.mjs) gives the exact source substitutions, test targets and full names. Each probe checks out tracked files into new private scratch, applies exactly one substitution, requires that exact case to fail an assertion and reruns it after restoring the original source. A passing faulty version or a failed correction is a failed decision check. An unmatched edit, compiler error, missing case, skip, process error or non-assertion panic cannot stand in for the required evidence. A production refactor that moves a decision must update its substitution in the same review.

Each shard removes its source copy on exit. Desktop probes copy the installed dependencies into scratch and run discovery and execution in that copy. Rust probes reuse a group-owned target until group teardown. Use the runner for cleanup on interruption. A worker killed with SIGKILL cannot run its own cleanup handler.

The runner collects only the outcome of each pair. Raw diagnostics stay private. The two coverage shards write their measured counts into `groups[].coverage` in the protected report. To compare actual counts with the [reviewed baseline](../scripts/feature-tests/coverage.json), use the Evidence path from the full local group.

```sh
node -e 'console.table(require(process.argv[1]).groups.find(g=>g.name==="decisions").coverage)' "$report"
```

## Branch inventory and fault results

Each row describes the wrong behavior and the assertion that passed after correction. The short case descriptions identify the tests in the linked probe list. Service orchestration, including real Run history, remains covered separately by the existing named fixtures.

| Fault | Faulty decision | Corrected expectation and other branch coverage |
| --- | --- | --- |
| validation | Accepted an orphan | Every Step requires a path from the start. The runs target also rejects malformed graphs, cycles and invalid inputs. |
| reference | Accepted an unguarded optional reference | A missing value needs a typed fallback. False is valid, zero and an unknown reference are invalid. The runs target covers joins and nested results. |
| route | Fallback true displaced explicit false | Missing uses true, false routes to no and true to yes. Route evidence records whether the fallback was used. Composition covers Loop returns and limit fallbacks. |
| service-route | Inverted equality during execution | Desktop and MCP agree on both routes and skipped Steps after concurrent edits and restart. |
| service-stale | Accepted approvals after the Workspace head moved | The stale round fails and a new round requires independent, fresh sessions. |
| service-duplicate | Repeated a POST with an outstanding intent | Exactly one issue creation reaches the simulator across two restarts, and the completed edit survives. |
| approval | Moving a Step in a Loop changed approval identity | Nested presentation edits preserve identity. A result field named name or layout still invalidates it. The approvals target covers referenced file edits, gates and snapshot reuse. |
| generation | Inverted the import generation check | A replacement import cannot override a Run from its predecessor. |
| override | Allowed Operate to override | Only Override on the matching Workflow and generation permits intervention. |
| scope | Reversed the Workflow key check | Authoring and execution both require the granted source. |
| fullAccess | Preserved unrestricted access during a gate | A pending decision suspends remembered authorization. |
| budget | Retained malformed output | Retry and fallback both discard invalid results. |
| reset | Picked the earlier deadline | Retry waits for both the provider and local delay. |
| resume | Replayed a saved branch result | Resume validates the durable result without starting another attempt. |
| socket | Allowed a different socket family | Only local stream and sequenced-packet pairs are accepted by the SDK exception. |
| retry | Scheduled one extra retry | Budgets 0, 1 and 2 allow exactly that many retries. At 1 ms before each deadline nothing advances. Exhaustion takes the fallback. Recovery covers provider reset, restart and uncertain effects. |
| review | One approval advanced a split Review Round | The scripted specialized pair requests changes on disagreement. The reviews target also covers stale and partial evidence, adjudication and sequential critique. |
| cleanup | Stale reviewed head authorized cleanup | Broker evidence must match head, target, repository, action and successful outcome. The projects and Workspace cleanup fixtures cover ownership, dirt, Git locks, retained work and interrupted cleanup. |
| boundary-classification | Reported all ignored files as generated | A local merge leaves the ignored draft and verified output intact. Only removing the synthetic draft permits cleanup. The fault changes the reported classification alone. |
| boundary-visibility | Retained events after an Attempt became sensitive | Replay drops the withdrawn Attempt and keeps a permitted sibling. |
| release | Accepted an empty Amplify step list | An exact job and revision need at least one step and every step must succeed. Pending and failed steps stay distinct. |
| terminal | Exposed a value after a blank line | The service masks continuation text across reads and retains later ordinary output. |
| graph | Deleted fallback changed exhaustion to failure | Removing a terminal limit destination changes the Loop to pause and leaves the source untouched. A missing destination is a no-op. Existing definition cases cover reconnects and stranded readers. |
| layout | Fit shrank below the zoom floor | Negative bounds center correctly at normal scale and both clamps. The wide graph fixture tests opening with Start visible. |
| run | Failed Run left an unreached card waiting | Terminal failure skips that card. A running pass can still reach its next card. |
| replay | Mismatched completion time exposed a result | The same Attempt needs a visible completion at the recorded time. A tied start alone, stale number and restricted result reveal nothing. |
| attempt | Watch moved a pinned selection to the newest Attempt | Inspector keeps Attempt 1 when 3 arrives and switches to 3 when 1 becomes restricted. |
| activity | Reused Attempt number across Iterations exposed a hidden event | Reconnect preserves only the authorized Iteration and retry. Foreign Runs and removed Steps are excluded. |
| redaction | Revealed nested sensitive data | Evidence masks sensitive objects, restricted objects, credential keys and bearer strings. False, zero, empty, null and missing retain distinct meanings. |
| watch | Older cursor replaced a newer frame | The client retains the current cursor and authorized decisions, discards duplicate events and clears a request error after a successful action. |
| request | Accepted a trust field on a Workflow source | Unknown source fields are rejected. Omitted mode defaults to isolated, zero retention survives decoding and an absent revision remains absent. |
| reply | Returned a service error as data | A private socket pair distinguishes empty success, service error and malformed JSON. The replies target separately rejects invalid authentication headers. |

## Combined Rust coverage

Use Rust 1.100.1 with the native [Linux prerequisites](linux.md), Node 22.24.0 and the desktop bundle. The full command needs a Linux host that supports the sandbox, local sockets and scripted providers. Run against a trusted checkout.

```sh
rustup component add llvm-tools-preview
npm --prefix desktop ci
npm --prefix desktop run bundle
python3 scripts/rust_coverage.py
```

The full command requires at least 90% production line coverage and at least one covered line in every Rust source module. It builds both desktop launchers, the service and MCP with all features, then runs unit and integration tests. The four live account cases and seven staged SDK cases retain their normal ignore flags. LLVM records service hits continuously so killing a test service preserves counters. Each production file and line counts once even when several tests exercise it. Only the two test-only Rust modules are excluded.

The hosted CI command `python3 scripts/rust_coverage.py --hosted` runs workspace unit tests and the hosted integration suites, including recovery. It has a separate 54% floor across the same production sources because it omits suites that need the local sandbox. Both commands require unit tests alone to cover at least 19% of the workspace and every mapped line of the Grant, Authorization and workflow Availability implementations and the recovery module. These checks measure lines. Mutation tests separately check that assertions detect incorrect outcomes.

Run `node scripts/feature-tests/decisions.mjs --rust-units` to repeat the CI mutation checks against the Git index. The runner uses private copies and a temporary Cargo target. The locked crates must already be cached. It requires the named assertion to fail on the changed code and pass on the original code.

## Focused coverage baseline

The baseline stores covered lines and total executable lines, followed for TypeScript by covered and total branch outcomes. Every measured file has its own minimum covered counts. A gain elsewhere cannot offset a loss. Missing entries stop verification. For intentional changes, review the missed decision, update the corresponding probe and tests, then review the baseline change. Absolute floors allow new code to enter the denominator immediately. A same-file gain could hide a different lost path, so the exact fault pairs remain required.

| Scope | Files | Lines | Branch outcomes |
| --- | ---: | ---: | ---: |
| TypeScript | 10 | 1,549/1,761 (88.0%) | 1,547/2,032 (76.1%) |
| TSX | 33 | 437/1,956 (22.3%) | 485/3,162 (15.3%) |
| Service and MCP | 44 | 1,342/10,858 (12.4%) | Unsupported |
| Shared API | 1 | 23/43 (53.5%) | Unsupported |
| Native desktop | 3 | 0/125 (0%) | Unsupported |

- The [TypeScript instrumenter](../scripts/feature-tests/coverage.mjs) enumerates tracked source files before loading tests. It counts distinct executable statement starts and expression-bodied arrow starts in the original source. It records both outcomes of if, ternary and loop predicates, logical short circuits and nullish coalescing. It preserves the original predicate value and evaluates it once. Switch arms, implicit iteration, optional chaining, exceptions, JSX markup and continuation lines have no separate probes. It runs the desktop group through Node and Vite. Type declarations, CSS, dependencies, generated bundles and test modules are outside these counts.
- Rust uses the production binary line maps from LLVM, including the unlaunched MCP and both native targets. It intersects those unique file and line pairs with the executed service binary unit tests, shared API tests and replies target. It excludes dependencies, build scripts, generated code and test-only lines. A missing production source map stops the group. Stable rustc lacks branch instrumentation. The integration test processes, scripted review, native smoke and benchmark provide separate behavior checks and contribute no hits to this baseline.
- All percentages describe this focused test selection only. Unloaded production files contribute zero hits. The earlier eight-module figure and the installed client measurements cover different scopes.

## Local verification

Linux, Node 22.24.0, Rust 1.100.1 and its LLVM 23.1.5 tools. These are wall times on a shared machine with concurrent builds, offline dependency caches and fresh mutation targets.

| Revision | Selection | Result | Seconds |
| --- | --- | ---: | ---: |
| `3036dd5` | Full decisions group | 21/21 | 517.445 |
| `3036dd5` | Desktop | 94/94 | 9.925 |
| `3036dd5` | API | 3/3 | 2.485 |
| `3036dd5` | Service binary | 21/21 | 2.289 |
| `3036dd5` | Scripted reviews | 12/12 | 49.894 |
| `034151a` tree | Delivery including runner and fuzz guards | 41/41 | 36.651 |
| `034151a` tree | Desktop | 94/94 | 16.583 |
| `034151a` tree | API | 3/3 | 3.159 |
| `034151a` tree | Service binary | 22/22 | 4.561 |
| `034151a` tree | Scripted reviews | 12/12 | 47.239 |
| `034151a` tree | Desktop coverage | 1/1 | 16.753 |
| `034151a` tree | Rust coverage | 1/1 | 274.006 |
| `034151a` tree | Layout fault pair | 1/1 | 1.485 |
| `034151a` tree | Quality | 5/5 | 42.240 |
| `034151a` | Repeat delivery | 41/41 | 11.327 |
| `034151a` | Repeat desktop coverage | 1/1 | 9.158 |
| `034151a` | Attempt selection fault pair | 1/1 | 3.967 |

A committed disposable deletion of the evidence test file at `008aa31` stopped desktop verification with exit 78 and an inventory mismatch (91 discovered, zero executed). All 19 fault pairs ran on `3036dd5`. After strengthening saved-report verification and combining #95, both coverage shards repeated the exact counts above. The updated verifier also accepted the earlier complete report against its independently reconstructed plan. The combined checks used a disposable checkout with Git tree `7af6e60720d2051352663e682bf0c331fd31fa13`, identical to `034151a`. All 606 identities matched discovery and the service validated the Workflow file using temporary state. The two test-only Rust modules, workflow/decisions.rs and fuzz.rs, are explicitly excluded from production maps.

This exercise did not repeat the entire service integration group, stage a Host SDK, execute a Workflow Run or publish anything. #100 and #101 own integrated enforcement and its cost.
