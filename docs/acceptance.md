# Linux MVP1 acceptance · 17 December 2026 UTC

**Release remains blocked on live GitHub evidence.** The offline checks cover A01–A13. The real Ubuntu installation and reboot check uses the same binaries as the staged desktop test. The live provider results are from prior disposable contract tests.

## Reproduction

Use the [Linux prerequisites](linux.md#build) on x86-64 with a populated package cache. Run from the checkout as an unprivileged user. The default suite uses temporary service state, local Git repositories, real sandboxed commands, scripted provider subprocesses and local HTTP fixtures. Keep the four opt-in account tests ignored.

```sh
npm --prefix desktop ci --offline
npm --prefix desktop run build
cargo build --offline --locked --release --workspace
cargo test --offline --locked --workspace --no-fail-fast
cargo test --offline --locked --test repair --test github --test triggers
cargo fmt --all -- --check
cargo clippy --offline --locked --workspace --all-targets -- -D warnings
desktop/node_modules/.bin/prettier --check desktop/src
scripts/smoke.sh
scripts/smoke.sh --benchmark
```

Build source `e0d5171207424fba033a7163427b1aa08afc299a` on `integration/mvp1` at `56f04f9` with Rust/Cargo 1.100.1, Node 22.24.0, npm 10.9.9 and Vite 7.3.8. Local tests used Git 2.43.0, bubblewrap 0.11.0 and kernel 7.2.15-76070215-generic. Release SHA-256 digests for this build follow. Local build paths and toolchain changes can affect hashes.

```text
ef2a45cb0a7080c7c90b2370923609d6f68800bb212166d4c354e15e850bb961  agent-graph
6fd009e67d7cfcef22ff2618d717b0a6bd0117553c874bc2b39bf81078cb22be  agent-graph-service
c9228019b78bb2a12a6c493fe9180faaeb8d1df7360b67c9692c947bf2a98643  agent-graph-mcp
```

The smoke and benchmark each stage the installed release in a temporary home with a private bus and Xvfb. They never install a host unit. Run the benchmark alone. A target miss returns a failure after the measurements.

## Scenario evidence

**201 passed, 0 failed, 4 ignored** in the offline workspace suite. The separate delivery rerun passed all 33 tests (20 GitHub, 4 repair, 9 triggers), already included in the 201. Frontend build, release workspace build, Rust formatting, Prettier and Clippy with warnings denied passed.

These results use the [MVP1 scenario definitions](specs/mvp1.md#release-acceptance-scenarios). Names in backticks identify Cargo integration test targets or installed exercises in [scripts](../scripts). Service checks observe operations, Watch events and external effects. Controlled clocks and event checkpoints exercise deadlines and interruption without paid sessions.

| Case | Result and reproducible evidence |
| --- | --- |
| A01 | Passed offline on the staged desktop and in the guest, described below. |
| A02 | Passed. `mcp_smoke.py` creates via MCP, renames visually, edits on disk and reloads in both clients, comparing the whole definition. `workflow_editor.py`, `composition` and `mcp` reject missing references, cycles and stale revisions without overwriting the competing edit. |
| A03 | Passed with scripted CLIs. `repair` and `github::delivery` reproduce the duplicate export assertion at line 42, a passing rebuild, overlapping sessions, Claude approval then Codex dissent, attributed feedback and a second assessment of a new commit before publication. |
| A04 | Passed offline. `github` exercises a local bare remote and simulated test/demo issue 482. Two reviewed heads update one PR (7). Changed head and stale rollup both block merge. Fresh evidence and a gate allow one merge. Unrelated deployments do not count. Failed deployment 88 requires retry before matching Actions run 42 in Test East succeeds. These identifiers are fixtures. |
| A05 | Passed. `reviews` rejects invalid, missing and stale evidence, retains a valid sibling only for the same revision and checks critique, adjudication and restart. `review_inspector.py` exposes pinned evidence and verdicts. |
| A06 | Passed. `composition` separates Attempts in the same Iteration, checks absence of skipped output, permits the fifth exit, exercises failure and fallback on overrun and restores a Run-local extension after restart. |
| A07 | Passed. `composition`, `approvals` and `runs` retain frozen nested files on restart and retry, expose changes on a new Run, preserve layout-only trust and gate only reached children. |
| A08 | Passed. `mcp`, `commands` and `approvals` exercise independent authoring, Observe, Operate and Override, revoked access, removed gates, explicit Full access and kernel denial. Forbidden reads, writes, network and planted credential exposure are checked in the sandbox and authorized client surfaces. |
| A09 | Passed in parts. Real guest reboot for retry and gate. `recovery`, `scripts` and `github` separately crash the service during ambiguous writes. Confirmed results survive another restart, unknown effects stay blocked and verification never redispatches a completed write. No real remote write during reboot. |
| A10 | Passed. `agents::writers` and `projects` run isolated writers, force conflicts and failed validation, exhaust the recovery budget, and retain dirty and unmerged work after cancellation and retention expiry. |
| A11 | Passed across fixtures. `triggers`, `github`, `mcp` and `trigger_smoke.py` exercise manual, agent, schedule, webhook, repository and Workflow events, overlap, grant and trust checks. `runs` covers caps, independent failure, restart and deployment Dependencies held past merge. These are separate cases, not an exhaustive source-by-policy matrix. |
| A12 | Passed. `monitor.py`, `replay.py` and `command_steps.py` check the exact failed assertion, follow-off scroll position, reviewer switching, split view, live arrivals, historical Attempts, no future failure or live controls during Replay and reconnect without duplicate events. |
| A13 | Passed across fixtures. `agents`, `recovery`, `commands`, `github` and `approvals` distinguish quota reset, expired login, timeout, failed CI, gate rejection and failed deployment. `replay.py`, `approvals.py` and `command_steps.py` exercise alerts, rejection and retry guidance. Scripted Watch frames supply some failure states. |

## External evidence

The [provider contracts](agents.md#contract-evidence) recorded on 17 December used disposable repositories, signed-in Codex 0.178.0 (gpt-6.3-astra, high), Claude Code 2.1.351 (claude-haiku-5-5, low) and Antigravity 1.5.32 (gemini-4-hydrogen-low, low). All returned structured 42, resumed and were cancelled. Codex streamed tool output and wrote a private file. Claude and Antigravity streamed responses and asked a question on resume. The provider implementation is unchanged since the evidence at `4825cb0`. These are prior adapter checks. This run used no account, live provider interaction or paid session. No claim of live quota, authentication failure or interruption coverage.

**Live delivery remains unverified.** No approved test repository or environment was available. No live issue, PR, checks, reviews, merge revision or deployment were produced. Follow [the dedicated repository procedure](issue-to-pr.md) once authorized. Offline results cannot establish live delivery.

## Installed checks and reboot

- **A01 passed offline.** Register a disposable repository, launch a Developer Command Step and wait for streamed output. `disconnected_implementation` closes the desktop after the MCP observer exits. It releases the writer using a file in its private Workspace and observes its result before reconnect. The original repository stays unchanged. Desktop and MCP show the same Run, preserved events, one Attempt and completed output. This uses a real shell in place of a paid implementation session.
- **Desktop checks passed.** The [gallery](design/README.md) calls for decisions before active work, project filtering, visual Step configuration, both reviewers on one commit and a path from the combined view to individual evidence and back. The installed tests check those states, the failed assertion, keyboard shortcuts, saved panel sizes, tabs, theme and viewport. This is behavioral comparison, without pixel matching. The smoke exercises a real service first, then substitutes a Watch endpoint for controlled interleaving and reconnect.
- **Editor timing.** One installed smoke sample of the three-Step review example measured 44 ms from Edit Workflow to visible editor controls, 83 ms from Save to the Saved indicator, and 3.009 s from an external write to Changed on disk. The disk check polls every three seconds. These wall times include WebDriver overhead. The smoke checks the file after saving and compares the entire reloaded JSON in both clients.
- **Notifications passed.** In-app grouping, quiet hours, muted stalls, restricted questions, and direct navigation to a decision or question are covered. The Tauri command runs libnotify `notify-send` 0.8.3. A private D-Bus service accepts the Run number and category and invokes Open for the question. This checks the command, message boundary and navigation, without testing a distribution's graphical notification shell.

### Fresh installation

**Passed.** The launcher and user unit validated. The installed app displayed Connected on both boots. Linger was enabled with no tester login sessions, and the service was enabled and active with zero restarts on each boot. The kernel boot ID prefix changed from `6a254a4e` to `c26ea4f5` and the user unit invocation prefix from `20cc3fee` to `e132d02c`. Run 1 progressed to a gate while disconnected. After approval and an invalid result, its 45-second retry was due at 06:14:30.279 UTC. The rebooted service raised exactly one new gate 1 ms later. Run 2 retained its original gate. The installed MCP observer matched the earlier event prefix and completed Step, and the reopened desktop showed the gate. The VM was shut down and its disposable overlay removed.

Use a disposable Ubuntu 24.04 VM with systemd, an empty unprivileged home, linger enabled and no graphical login or provider accounts. This check used KVM, two vCPUs, 2 GiB RAM and restricted networking. Install the runtime packages from [the Linux guide](linux.md#build), including Git, GTK 3, WebKitGTK 4.1, WebKitWebDriver 2.52.6, Xvfb, D-Bus, desktop-file-utils and Python. No compiler is required inside the guest. Stage exactly the following with paths preserved and verify checksums on arrival.

- `target/release/agent-graph`, `agent-graph-service` and `agent-graph-mcp` from the same build, and Node 22.24.0 as `runtime/node`.
- `scripts/install.sh`, `packaging/agent-graph.service`, `packaging/agent-graph.desktop`, `desktop/src-tauri/icons/icon.png`.
- `scripts/reboot.py`, `scripts/desktop_driver.py` and `scripts/mcp_smoke.py`.

In the guest only, use the test user's environment with its user bus. Run the installer from the staged root once. Check the unit before and after reboot.

```sh
PATH="$PWD/runtime:$PATH" scripts/install.sh
desktop-file-validate ~/.local/share/applications/agent-graph.desktop
systemd-analyze --user verify ~/.config/systemd/user/agent-graph.service
loginctl show-user "$USER" -p Linger -p Sessions
systemctl --user is-enabled agent-graph.service
systemctl --user is-active agent-graph.service
systemctl --user show agent-graph.service -p InvocationID -p NRestarts
test -S "$HOME/.local/state/agent-graph/control.sock"
```

Run this block with `phase=before` and wait for the two Run checkpoints. Immediately reboot **only the disposable VM** through its hypervisor. After user service startup repeat the checks above without reinstalling, then run the block with `phase=after`. Power down the VM. Discard the writable overlay, including the private test grant and any leftover checkpoint in case of interruption.

```sh
AGENT_GRAPH_DISPOSABLE_GUEST=1 TAURI_WEBVIEW_AUTOMATION=true \
GDK_BACKEND=x11 GIO_USE_VFS=local GSETTINGS_BACKEND=memory NO_AT_BRIDGE=1 \
WEBKIT_DISABLE_DMABUF_RENDERER=1 LIBGL_ALWAYS_SOFTWARE=1 \
xvfb-run -a dbus-run-session -- python3 -B scripts/reboot.py "$phase"
```

The guest exercises a project Workflow with a four-second wait, a Human Approval Gate and a deliberately invalid output with one delayed retry. It contains no test-only service hooks. The observer grant and original Watch frame stay inside the guest in a mode-0600 checkpoint. The after check requires a different kernel boot ID, an identical pending Run, the original event prefix, unchanged completed Step and first Attempt, and a gate when the retry becomes due.

## Linux client measurements

**Scope.** Pop!_OS 24.04 x86-64, Intel Core Ultra 7 155H (16 cores, 22 threads), 62 GiB usable RAM. Installed Tauri 2.13.1 release, React 19.3.1, React Flow 13.1.0, GTK 3.24.41, WebKitGTK and WebKitWebDriver 2.52.6, X11 Xvfb, 1080 × 740 CSS pixels at scale 1. No physical display, DRI3 acceleration or provider process. The service is a separate process. The driver, X server, service and synthetic producer are excluded from the client totals.

### Final default launch under Xvfb

Run `scripts/smoke.sh --benchmark` with no renderer override. All five targets passed on this X server when counting proportional resident memory. The specification does not name an accounting method. A summed RSS limit of 200 MB would fail.

| Measure | Target | Observed on the installed client |
| --- | --- | --- |
| Cold process launch | <2 s | 1.181, 1.172, 1.197, 1.193, 1.182 s |
| Idle memory | <200 MB | 162.76 MB proportional set size (PSS). Summed RSS 385.00 MB |
| Idle CPU | <1% of one core | 0.067% |
| Pan | ≥60 fps | 319 changed frames / 5.006 s = 63.72 fps |
| Zoom | ≥60 fps | 324 changed frames / 5.002 s = 64.77 fps |
| Input to visible response | <100 ms | 30 selections, median 23 ms, p95 28 ms, max 29 ms |

| Process | Mean PSS (MB) | Mean RSS (MB) | CPU (%) |
| --- | ---: | ---: | ---: |
| Tauri shell | 56.68 | 152.54 | 0.000 |
| WebKit network | 15.91 | 50.99 | 0.000 |
| WebKit web content | 90.17 | 181.48 | 0.067 |
| Service, excluded | 8.28 | 10.74 | 0.000 |

### Measurement boundaries

1. Time five new processes from WebDriver session request to Connected, Dashboard and enabled Start Run. The first starts with empty application state. The remaining four reuse that home. File caches are warm and the service is already ready. No kernel caches were dropped.
2. Let the fifth process settle for five seconds. Sample the entire driver child tree and the separate service seven times at five-second intervals over 30.064 s, without WebDriver polling. Require stable membership including both WebKit processes. Average Linux `smaps_rollup` byte counts in decimal MB. PSS apportions shared pages and can vary with other programs. RSS double-counts shared mappings and exceeds 200 MB. CPU is the change in user plus system process ticks divided by clock frequency and elapsed wall time.
3. Stop the service and open a fresh installed client against the same public Unix Watch protocol. Send the full 500-Step graph (499 implicit edges), with 20 running Steps each producing one distinct agent message per 200 ms batch, about 100 events/s. Observe live updates and check the Replay event count. This tests client ingestion and rendering, without modelling provider execution or Coordinator throughput.
4. Dispatch mouse drag then wheel events through the graph pane, one per rendering opportunity, for five seconds each. Count only frames with a changed viewport transform. Dispatch alternating Alt+Down and Alt+Up through the app with 100 ms between samples. Time to the first animation frame after the corresponding visible inspector heading is observed. The measured run received 25, 25 and 18 batches respectively. These are WebKit rendering opportunities and synthetic input timings. They exclude device latency and physical scanout. The virtual display can schedule more than 60 callbacks/s.

### Regressions and corrections

- On the original client, an exploratory 500-Step run measured 41.35 fps pan and 56.16 fps zoom. A repeat with a fixed four-pixel drag increment stalled, timed out on input and missed both animation targets. An intermediate memoization-only build also timed out, with a native allocator error on teardown. Neither occurred in the final run. These early runs overlapped other work and are diagnostic only.
- Full Watch frames were replacing graph objects even for a message-only update. The client now compares the displayed Step and edge data, limits React Flow rendering to visible elements above 100 Steps and keeps selection independent of graph geometry. The inspector reuses unchanged activity rows. Before separating selection, 30 changes took 116–186 ms with the fallback renderer. Afterward the maximum was 37 ms on the same graphics path.
- Before renderer selection, a separate unmodified Xvfb launch of the optimized graph client measured 206.07 MB PSS, 446.51 MB summed RSS, 0.133% CPU, 57.05 fps pan and 60.14 fps zoom. Five launches took 1.159–1.234 s and 30 inputs took at most 29 ms. Both PSS and pan missed. The same executable with `WEBKIT_DISABLE_DMABUF_RENDERER=1` passed at 162.72 MB PSS, 65.07 fps pan and 64.70 fps zoom. The Linux shell now queries DRI3 at startup on X11, before GTK initializes. It selects this fallback only when the server lacks DRI3. Explicit renderer settings, Wayland sessions and unavailable displays bypass the probe. No Wayland or hardware-accelerated performance result is claimed.
- The old smoke command could finish all assertions but lose a cleanup race with the desktop portal's document mount. A dedicated test bus prevents session service activation. The test now supplies its own notification service and calls the real client utility.
