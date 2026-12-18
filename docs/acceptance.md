# Linux MVP1 acceptance · 17 December 2026 UTC

**[Live issue-to-deployment delivery passed](#live-github-delivery) in the private test repository.** The offline checks cover A01–A13. The Ubuntu guest ran the installed production desktop, service and MCP adapter without WebDriver. The separate installed smoke exercise uses a test desktop for automated WebDriver coverage. The original offline suite, installed checks, provider contracts and live delivery used the revisions identified below.

## Reproduction

Use the [Linux prerequisites](linux.md#build) on x86-64 with a populated package cache. Run from the checkout as an unprivileged user. The default suite uses temporary service state, local Git repositories, real sandboxed commands, scripted provider subprocesses and local HTTP fixtures. Keep the four opt-in account tests ignored.

```sh
npm --prefix desktop ci --offline
npm --prefix desktop run build
cargo build --offline --locked --release --workspace
cargo build --offline --locked --release -p agent-graph --features test-automation --bin agent-graph-test
cargo test --offline --locked --workspace --no-fail-fast
cargo test --offline --locked --test repair --test github --test triggers
cargo fmt --all -- --check
cargo clippy --offline --locked --workspace --all-targets -- -D warnings
desktop/node_modules/.bin/prettier --check desktop/src
scripts/smoke.sh
scripts/smoke.sh --benchmark
```

Runtime and test source `d6f49b82b1d025131c5a3155a51643cb559f07b9` with Rust/Cargo 1.100.1, Node 22.24.0, npm 10.9.9 and Vite 7.3.8. Local tests used Git 2.43.0, bubblewrap 0.11.0 and kernel 7.2.15-76070215-generic. Release SHA-256 digests for this build follow. Local build paths and toolchain changes can affect hashes.

```text
77dd3d082870e27793d7a4a10669f4f04b58cc9747ed3deb295492cf1a96cd04  agent-graph
deb886b9c9e24ac2bbf334b524ad7fbcd197e7726dac54e7a3ab31e19714a82c  agent-graph-service
22f9ec96700c53357520a98655052d5af54a257f38a73cbf322060f942ccbdf4  agent-graph-mcp
d1fc1795137fa63b3f2fb858bce78971479f82128dd2c144d8348d255e2785d0  agent-graph-test
```

The smoke and benchmark stage the installed release in a temporary home with a private bus and Xvfb. Both require the production client to reject WebDriver with code 78. They then copy the separate optimized test executable into the disposable installation before launching the service. The test program shares the desktop implementation and embedded frontend. The normal installer never selects it. Neither check installs a host unit. Run the benchmark alone. A target miss returns a failure after the measurements.

## Scenario evidence

**224 passed, 0 failed, 4 ignored** in the offline workspace suite, including 25 GitHub, 4 repair and 10 Trigger tests. Frontend build, release workspace build, Rust formatting, Prettier and Clippy with warnings denied passed.

Since this run, Workflows no longer call other Workflows ([ADR 0025](adr/0025-one-file-per-workflow.md)). Rows A07, A08, A10 and A11 below describe the current tests; their earlier nested-Workflow fixtures were removed with that capability. The suite totals above predate the change.

These results use the [MVP1 scenario definitions](specs/mvp1.md#release-acceptance-scenarios). Names in backticks identify Cargo integration test targets or installed exercises in [scripts](../scripts). Service checks observe operations, Watch events and external effects. Controlled clocks and event checkpoints exercise deadlines and interruption without paid sessions.

| Case | Result and reproducible evidence |
| --- | --- |
| A01 | Passed offline on the staged desktop and in the guest, described below. |
| A02 | Passed. `mcp_smoke.py` creates via MCP, renames visually, edits on disk and reloads in both clients, comparing the whole definition. `workflow_editor.py`, `composition` and `mcp` reject missing references, calls to other Workflows and stale revisions without overwriting the competing edit. |
| A03 | Passed with scripted CLIs. `repair` and `github::delivery` reproduce the duplicate export assertion at line 42, a passing rebuild, overlapping sessions, Claude approval then Codex dissent, attributed feedback and a second assessment of a new commit before publication. |
| A04 | Passed offline. `github` exercises a local bare remote and simulated test/demo issue 482. Two reviewed heads update one PR (7). Changed head and stale rollup both block merge. Fresh evidence and a gate allow one merge. Unrelated deployments do not count. Failed deployment 88 requires retry before matching Actions run 42 in Test East succeeds. These identifiers are fixtures. |
| A05 | Passed. `reviews` rejects invalid, missing and stale evidence, retains a valid sibling only for the same revision and checks critique, adjudication and restart. `review_inspector.py` exposes pinned evidence and verdicts. |
| A06 | Passed. `composition` separates Attempts in the same Iteration, checks absence of skipped output, permits the fifth exit, exercises failure and fallback on overrun and restores a Run-local extension after restart. |
| A07 | Passed. `composition`, `approvals`, `runs` and `scripts` retain frozen Loop bodies, inline scripts and files on restart and retry, expose changes on a new Run, preserve layout-only trust and ask a body gate on every pass that reaches it. `legacy` loads Runs stored before ADR 0025: the service fails each unfinished one that calls another Workflow when it loads its state, drops its queued work, keeps its events and evidence, and refuses every action on it. Saved Workflows that call no other Workflow keep their execution revision and approval. |
| A08 | Passed. A Developer Command built and ran a Cargo project with a local crate dependency and ran an npm test using a read-only SDK export. MCP accepted an ordinary task-scheduler path and refused credential literals. `mcp`, `commands` and `approvals` exercise independent authoring, Observe, Operate and Override, revoked access, removed gates, explicit Full access and kernel denial. Forbidden reads, writes, network and planted credential exposure are checked in the sandbox and authorized client surfaces. |
| A09 | Passed in parts. Real guest reboot for retry and gate. `recovery`, `scripts` and `github` separately crash the service during ambiguous writes. Confirmed results survive another restart, unknown effects stay blocked and verification never redispatches a completed write. No real remote write during reboot. |
| A10 | Passed. The restart fixture holds one path agent open while another completes, verifies the third branch remains behind the cap and preserves the finished result across interruption. `agents::writers` and `projects` run isolated writers, force conflicts and failed validation, exhaust the recovery budget, and retain dirty and unmerged work after cancellation and retention expiry. |
| A11 | Passed across fixtures. `triggers`, `github`, `mcp` and `trigger_smoke.py` exercise manual, agent, schedule, webhook, repository and Workflow events, overlap, grant and trust checks. `runs` covers caps, independent failure, restart and deployment Dependencies held past merge. The six incoming sources each exercise skip, queue, replace and parallel against a matching desktop Run awaiting initial approval. This covers 24 combinations at that checkpoint. |
| A12 | Passed. `monitor.py`, `replay.py` and `command_steps.py` check the exact failed assertion, follow-off scroll position, reviewer switching, split view, live arrivals, historical Attempts, no future failure or live controls during Replay and reconnect without duplicate events. |
| A13 | Passed across fixtures. GitHub tests cover direct HTTP refusals, human sign-in after a write receives 401, rate-limit reset with gate renewal, and a local receive-pack rejection from a pre-receive hook. `agents`, `recovery`, `commands`, `github` and `approvals` distinguish quota reset, expired login, timeout, failed CI, gate rejection and failed deployment. `replay.py`, `approvals.py` and `command_steps.py` exercise alerts, rejection and retry guidance. Recovery fixtures drive real Watch categories, timed alerts and the disconnected service notification path. Scripted Watch frames supply deterministic UI interleavings. |

## External evidence

**Prior evidence.** The four opt-in tests passed on `b0816f4b6c9ee8defce4ce13a4f546c21e8e0228` on 17 December 2026 UTC. The [provider contracts](agents.md#contract-evidence) checked Codex readiness and ran one disposable workflow per installed CLI with its existing sign-in. Codex 0.178.0 (`gpt-6.3-astra`, high), Claude Code 2.1.351 (`claude-haiku-5-5`, low) and Antigravity 1.5.32 (`gemini-4-hydrogen-low`, low) each returned `{"answer":"42"}`, resumed the same session and accepted Run cancellation. Codex streamed tool activity and wrote a file only in the private Workspace. Claude and Antigravity each asked for confirmation of 42 on resume. The current offline run did not repeat any paid sessions. These short checks did not exercise unattended token refresh, quota errors, expired sign-in or the Interrupt action.

### Live GitHub delivery

**Run 1 succeeded on 17 December 2026, 12:34:08–12:37:29 UTC.** The edited [Issue to PR example](issue-to-pr.md#single-owner-live-exercise) ran against a private, initially empty repository. The frozen root Workflow revision was `df06f62b1945d87d9889f96e3b791d23ca676a225bfc175d08f40a69dcdb8b26`. Evidence links require repository access.

| Checkpoint | Observed evidence |
| --- | --- |
| Input | [Issue #1](https://github.com/BrandonTRamos/Agent-Graph-Test/issues/1), open at lookup. Base `main` at `5ff5759b54c9e41c959f8d35d38e5dd9692d0302`. The mixed-sign assertion failed at `test.c:9` before repair. |
| Implementation | Codex 0.178.0, `gpt-6.3-astra`, high. Changed only `sum.c` in the isolated Workspace. Build and regression test both exited 0. Clean candidate `734a1058b4ebaf866120a6d83f6970cc4cc7317f`. |
| Internal review | Claude Code 2.1.351, `claude-fable-5-2`, high requested. Watch showed two distinct, overlapping read-only sessions. Both reports pinned the base and candidate above. Correctness and C safety each returned `approve` with no findings. Combined `approved: true` on the first pass. |
| Publication and CI | [PR #2](https://github.com/BrandonTRamos/Agent-Graph-Test/pull/2), `agent-graph/issue-1` into `main`. Published head and check rollup matched the reviewed commit. [ci](https://github.com/BrandonTRamos/Agent-Graph-Test/actions/runs/50054407472/job/154308787753) completed with `SUCCESS`. Merge recheck saw `CLEAN`, no reviews, null review decision and no required checks. |
| Merge | One guarded merge. [4dcd6fd8655e8fd5657359b9d50474d7dec67468](https://github.com/BrandonTRamos/Agent-Graph-Test/commit/4dcd6fd8655e8fd5657359b9d50474d7dec67468) had the recorded base and reviewed head as parents. GitHub confirmed the PR merged and issue closed. |
| Verification | [Actions run 50054489157](https://github.com/BrandonTRamos/Agent-Graph-Test/actions/runs/50054489157) on push to `main` completed successfully at the merge SHA. [Deploy job 154309061972](https://github.com/BrandonTRamos/Agent-Graph-Test/actions/runs/50054489157/job/154309061972) matched deployment `8632085267` in `ag-test`. Watch reported pending, then `succeeded` with `state: success`, `conclusion: success` and `timedOut: false`. |

**Scope.** A temporary desktop test peer used the release service’s public socket. It simulated the five execution decisions and the publish and merge gates. No person approved these individual decisions. GitHub denied branch protection on this private plan (403). The sole collaborator was the owner. No reviewer was requested, no GitHub approval was submitted and `ci` was optional on GitHub. The test operator checked its success before releasing the simulated merge gate. Required-review enforcement, stale-head races and CI repair retain offline coverage. The deployment wrote and verified a runner-local release marker only. The Host scoped existing GitHub authentication to the disposable checkout and repository. The temporary grant and private memory-backed state were removed.

**Service revisions.** Run 1 started at `a82be22d4e058f3d4768a749589c4e1def666183`. The bootstrap deployment revealed that GitHub attributed the status to the owner and the deployment to Actions. A regression reproduced the previous unknown result. At the publication gate the isolated service restarted on `c1c7d6d1033354c73c74cea8bd965af2de3a33ca` with identical Watch evidence. The same Run published, merged and [verified the linked check](github.md#verify-an-actions-deployment). The bootstrap deployment did not count.

The confirmed merge returned the correct revision and `status: merged` alongside the pre-merge `state: OPEN`. Revision `2b3f731cfa6d57ce18b0267060977b86686b7465` corrects that field to `MERGED`. Verified offline without repeating the live merge. On that revision, 27 GitHub, 4 repair and 10 Trigger tests passed, including rejection of a different deployment ID and a failed check on the same SHA. Rust formatting and service Clippy with warnings denied passed.

## Installed checks and reboot

- **A01 passed offline.** Register a disposable repository, launch a Developer Command Step and wait for streamed output. `disconnected_implementation` closes the desktop after the MCP observer exits. It releases the writer using a file in its private Workspace and observes its result before reconnect. The original repository stays unchanged. Desktop and MCP show the same Run, preserved events, one Attempt and completed output. This uses a real shell in place of a paid implementation session.
- **Desktop checks passed.** The [gallery](design/README.md) calls for decisions before active work, project filtering, visual Step configuration, both reviewers on one commit and a path from the combined view to individual evidence and back. The installed tests check those states, the failed assertion, keyboard shortcuts, saved panel sizes, tabs, theme and viewport. The Workflow canvas is also compared by image: the [gallery](design/README.md#the-real-canvas-beside-the-mockup) shows committed screenshots of the real canvas, rendered from a fixture Workflow, beside the editor mockup. This is a visual comparison, not pixel matching. The smoke exercises a real service first, then substitutes a Watch endpoint for controlled interleaving and reconnect.
- **Editor timing.** One installed smoke sample of the three-Step review example measured 46 ms from Edit Workflow to visible editor controls, 75 ms from Save to the Saved indicator, and 3.017 s from an external write to Changed on disk. The disk check polls every three seconds. These wall times include WebDriver overhead. The smoke checks the file after saving and compares the entire reloaded JSON in both clients.
- **Notifications passed.** In-app grouping, quiet hours, muted stalls, restricted questions, and direct navigation to a decision or question are covered. The Tauri command runs libnotify `notify-send` 0.8.3. A private D-Bus service accepts the Run number and category and invokes Open for the question. This checks the command, message boundary and navigation, without testing a distribution's graphical notification shell. A separate service fixture confirms that saved owner preferences deliver a fixed-text message to a private receiver after restart with no desktop connected. The production guest checked real daemon receipt as described below.

### Fresh installation

**Passed on the installed production client and service.** The final check used a fresh Ubuntu 24.04.5 KVM guest with two vCPUs, 2 GiB RAM, restricted networking, systemd linger, no graphical login and no provider accounts. The stock namespace check failed with a bubblewrap loopback permission error. The [Ubuntu installation procedure](linux.md#ubuntu-2404-with-restricted-user-namespaces) installed the production binaries and profile as root and enabled the unit as an unprivileged user. The unit and desktop launcher validated. Standalone bubblewrap still failed after installation. The global namespace restriction remained 1. The root-owned coordinator ran under the enforcing service profile. A sandboxed shell and its subprocesses had the additional enforcing payload profile.

The guest used an isolated Xvfb display, software rendering and ordinary X11 keyboard and pointer events. No WebDriver, test desktop, automation flag or inspector was used. The production UI registered a disposable Git repository, opened its Workflow, issued an Observe grant, launched the first Run and approved the revision. A Developer Command checked isolation, printed its profile and committed a file in its private Workspace. The original checkout stayed untouched. The X11 exercise reopened the desktop, selected the review gate, enabled Linux notifications, approved the gate and saw the configured retry after a deliberately invalid result.

With the desktop closed during Run 2 and the user manager lingering without a login session, the production service delivered threshold and decision messages to COSMIC Notifications 1.12.0 on the guest user bus. D-Bus recorded the daemon returning IDs 1 and 2. The daemon was staged separately with its X11 libraries. Visible banner rendering and shell navigation in a full desktop session remain unverified.

The guest rebooted while Run 1 had a retry scheduled and Run 2 awaited approval. Boot IDs changed from `2af82a8e` to `8b92a1f6`. Unit invocations changed from `ae9f919ef8374d218b2b30478ce4146c` to `65e2966071254904b4dc06d61c4507b3`, with zero restarts. The installed MCP adapter returned an identical Watch frame immediately after reboot. The production dashboard reconnected and showed both Runs. The completed Command stayed unchanged, the second Run retained its gate and Run 1 requested exactly one fresh gate 1 ms after its deadline. The guest was powered off.

To repeat, install from a trusted staging directory using the Linux guide. Use the two-Run Workflow from `scripts/reboot.py` as a fixture in a disposable Project, allowing enough time for startup and reconnection. This check used an eight-second Command, one-second threshold and 60-second retry. Drive the production client in an isolated session and use the installed MCP adapter for Watch checkpoints. Reboot only the disposable VM. The separate WebDriver rehearsal from earlier builds requires the test client and cannot certify the production binary.

## Linux client measurements

**Scope.** Pop!_OS 24.04 x86-64, Intel Core Ultra 7 155H (16 cores, 22 threads), 62 GiB usable RAM. Installed optimized Tauri 2.13.1 test client, React 19.3.1, React Flow 13.1.0, GTK 3.24.41, WebKitGTK and WebKitWebDriver 2.52.6, X11 Xvfb, 1080 × 740 CSS pixels at scale 1. No physical display, DRI3 acceleration or provider process. The service is a separate process. The driver, X server, service and synthetic producer are excluded from the client totals.

### Final default launch under Xvfb

Run `scripts/smoke.sh --benchmark` with no renderer override. The harness passed using proportional resident memory. This is the existing harness convention and has not been confirmed as a release criterion. The specification does not name an accounting method. A summed RSS limit of 200 MB would fail.

| Measure | Target | Observed on the installed client |
| --- | --- | --- |
| Cold process launch | <2 s | 1.176, 1.222, 1.169, 1.221, 1.174 s |
| Idle memory | <200 MB | 163.05 MB proportional set size (PSS). Summed RSS 385.47 MB |
| Idle CPU | <1% of one core | 0.100% |
| Pan | ≥60 fps | 319 changed frames / 5.003 s = 63.76 fps |
| Zoom | ≥60 fps | 314 changed frames / 5.003 s = 62.76 fps |
| Input to visible response | <100 ms | 30 selections, median 23 ms, p95 27 ms, max 29 ms |

| Process | Mean PSS (MB) | Mean RSS (MB) | CPU (%) |
| --- | ---: | ---: | ---: |
| Tauri shell | 56.56 | 152.60 | 0.000 |
| WebKit network | 15.97 | 51.04 | 0.000 |
| WebKit web content | 90.52 | 181.83 | 0.100 |
| Service, excluded | 8.16 | 10.63 | 0.000 |

### Measurement boundaries

1. Time five new processes from WebDriver session request to Connected, Dashboard and enabled Start Run. The first starts with empty application state. The remaining four reuse that home. File caches are warm and the service is already ready. No kernel caches were dropped.
2. Let the fifth process settle for five seconds. Sample the entire driver child tree and the separate service seven times at five-second intervals over 30.062 s, without WebDriver polling. Require stable membership including both WebKit processes. Average Linux `smaps_rollup` byte counts in decimal MB. PSS apportions shared pages and can vary with other programs. RSS double-counts shared mappings and exceeds 200 MB. CPU is the change in user plus system process ticks divided by clock frequency and elapsed wall time.
3. Stop the service and open a fresh installed client against the same public Unix Watch protocol. Send the full 500-Step graph (499 implicit edges), with 20 running Steps each producing one distinct agent message per 200 ms batch, about 100 events/s. Observe live updates and check the Replay event count. This tests client ingestion and rendering, without modelling provider execution or Coordinator throughput.
4. Dispatch mouse drag then wheel events through the graph pane, one per rendering opportunity, for five seconds each. Count only frames with a changed viewport transform. Dispatch alternating Alt+Down and Alt+Up through the app with 100 ms between samples. Time to the first animation frame after the corresponding visible inspector heading is observed. The measured run received 25, 25 and 18 batches respectively. These are WebKit rendering opportunities and synthetic input timings. They exclude device latency and physical scanout. The virtual display can schedule more than 60 callbacks/s.

### Prior build regressions and corrections

- On the original client, an exploratory 500-Step run measured 41.35 fps pan and 56.16 fps zoom. A repeat with a fixed four-pixel drag increment stalled, timed out on input and missed both animation targets. An intermediate memoization-only build also timed out, with a native allocator error on teardown. Neither occurred in the final run. These early runs overlapped other work and are diagnostic only.
- Full Watch frames were replacing graph objects even for a message-only update. The client now compares the displayed Step and edge data, limits React Flow rendering to visible elements above 100 Steps and keeps selection independent of graph geometry. The inspector reuses unchanged activity rows. Before separating selection, 30 changes took 116–186 ms with the fallback renderer. Afterward the maximum was 37 ms on the same graphics path.
- Before renderer selection, a separate unmodified Xvfb launch of the optimized graph client measured 206.07 MB PSS, 446.51 MB summed RSS, 0.133% CPU, 57.05 fps pan and 60.14 fps zoom. Five launches took 1.159–1.234 s and 30 inputs took at most 29 ms. Both PSS and pan missed. The same executable with `WEBKIT_DISABLE_DMABUF_RENDERER=1` passed at 162.72 MB PSS, 65.07 fps pan and 64.70 fps zoom. The Linux shell now queries DRI3 at startup on X11, before GTK initializes. It selects this fallback only when the server lacks DRI3. Explicit renderer settings, Wayland sessions and unavailable displays bypass the probe. No Wayland or hardware-accelerated performance result is claimed.
- The old smoke command could finish all assertions but lose a cleanup race with the desktop portal's document mount. A dedicated test bus prevents session service activation. The test now supplies its own notification service and calls the real client utility.
