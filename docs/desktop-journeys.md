# Desktop journeys for Implement feature

The frozen [candidate inventory](feature-tests.md) requires two distinct, stateful journeys. The Firefox preview cannot satisfy installed evidence. Each process owns one case. Its identity includes its ordered checkpoints. A zero exit needs each checkpoint exactly once, in order, and the terminal pass line after cleanup. An assertion after readiness returns a failed case with the next expected checkpoint and replay ID. The checkpoint identifies the interval, which may contain several interactions. An unavailable driver, missing readiness, malformed output, interruption or timeout stops verification. The runner discards raw logs. Candidate-controlled assertions and markers still need code review.

## Reproduce

Use an isolated, account-free Linux checkout at a clean commit with the [offline prerequisites](offline-tests.md). The Workflow's reserved Command uses the locked install and both release builds in [run.sh](../scripts/offline/run.sh). For a focused local run in a disposable environment with the same tools and private Cargo target, use

```sh
npm --prefix desktop ci --ignore-scripts --offline --no-fund --no-audit
npm --prefix desktop run bundle
cargo build --release --offline --locked --workspace
cargo build --release --offline --locked -p agent-graph --features test-automation --bin agent-graph-test
node scripts/feature-tests.mjs --local desktop
node scripts/feature-tests.mjs --local canvas
node scripts/feature-tests.mjs --local installed
```

The desktop group includes React effect tests with simulated IPC. The canvas and installed ceilings are 300 and 900 seconds respectively, excluding release builds. Local runs cannot qualify a Workflow Attempt. Direct scripts are diagnostics only. Keep their output private. Never install the automation executable as a user client.

- **Preview.** [canvas_interactions.mjs](../scripts/canvas_interactions.mjs) runs the editor on loopback with a new Firefox profile. It checks ports, graph edits and routes, nested and Parallel Steps, reviewer rules, clipped labels, panning and a 640-pixel window. Preview validation and save use simulated IPC.
- **Installed.** [smoke.sh](../scripts/smoke.sh) runs on Xvfb with a private bus, profile and service. Staging checks all three production refusal flags independently before substituting the test-only client. Both WebViews count uncaught exceptions and unhandled rejections from startup. The installed session closes even after assertions and tracks client exit via Linux pidfds.
- **Editor.** `sh scripts/smoke.sh --editor` focuses on [the installed edit](../scripts/editor_journey.py). WebDriver traverses the toolbar and dialog forward and backward, activates New Workflow, exits with Escape, checks focus restoration and tabs onward. Both engines use the same design Workflow, insert and remove a Wait inside its Loop and rename Open pull request to Open PR. The installed client checks selection, Undo and Redo, validates and saves at narrow width, compares the complete expected definition through a scoped stdio MCP client and reopens it. The fixture never runs. The full [editor exercise](../scripts/workflow_editor.py) adds connections, validation errors, competing disk writes, reload and a real test Run. Naming checks cover native controls, visible labels and ARIA attributes. They do not exercise a screen reader.
- **Service and Watch.** Installed Runs cover reconnect, cancellation, gate rejection, retry and approval, correction history checked through MCP and disconnected work. Only after stopping the disposable service does [monitor.py](../scripts/monitor.py) supply scripted Watch frames on its private socket. The controlled stream covers reviewer switching, duplicate delivery, Replay across incoming events, future-result exclusion, unavailable live controls, theme and layout restoration and notification navigation via a private notification daemon. No provider or GitHub write is needed.

## Sensitivity and adjacent suites

On trusted source after the release builds, run `python3 -IB scripts/desktop_sensitivity.py "$image"` with the reviewed offline image directory. The exercise copies the release target and locked frontend dependencies into temporary storage. It rebuilds the test client with Save wired to Validate, restores and rebuilds it, then blocks only keyboard activation of New Workflow and restores it again. Only the test shell is relinked without Rust optimization to keep the proof inexpensive. Each trial drives the identical editor checks in a fresh namespace with a read-only image and no external network. A setup error cannot substitute for the expected checkpoint failure. The clone and targets are removed on exit. This separate maintainer exercise does not certify an Attempt.

For visual checks (#98), [canvas_preview.mjs](../scripts/canvas_preview.mjs) exposes `startPreview()`, `url(query)`, a private profile and `close()`. [preview.tsx](../desktop/src/preview.tsx) accepts file, select, view, run, focus and at. For installed views, [desktop_driver.py](../scripts/desktop_driver.py) provides `stage_test_desktop`, `Desktop(port, binary, driver_pid)`, `launch`, `click`, `key`, `evaluate` and `close`. Use the private bus and staged service lifecycle from [smoke.py](../scripts/smoke.py). For performance (#99), keep `sh scripts/smoke.sh --benchmark` separate. [benchmark.py](../scripts/benchmark.py) owns startup, process-tree sampling and the 500-Step, 20-stream Watch workload. Journey duration is not performance evidence.
