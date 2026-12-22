# Desktop journeys for Full verification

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
- **Legibility.** [legibility.js](../scripts/legibility.js) reads computed styles on the page as drawn, in both themes. It requires text of at least 13 px, WCAG AA text contrast, inputs and outlined buttons at 3:1 or better against their surroundings, and no animation when the system asks for reduced motion. The preview runs it on the editor and Runs, the installed journey on every main page, an approval, a failed Run, Parallel Branches, a reviewer and an Agent Session. Canvas text is checked at its 100% zoom size. Disabled controls are exempt from contrast, and single-sided rules count as decoration.
- **Service and Watch.** Installed Runs cover reconnect, cancellation, gate rejection, retry and approval, correction history checked through MCP and disconnected work. Only after stopping the disposable service does [monitor.py](../scripts/monitor.py) supply scripted Watch frames on its private socket. The controlled stream covers reviewer switching, a reviewer’s timeline in words with Raw JSON on demand, its findings and earlier rounds, duplicate delivery, Replay across incoming events, future-result exclusion, unavailable live controls, system theme changes announced as the desktop portal does, a theme chosen by keyboard, theme and layout restoration and notification navigation via a private notification daemon. It also reads the names WebKit computes for dashboard rows, graph cards, reviewers and Loop tags, compares the seven status icon shapes, and checks that only status changes and new decisions reach the open Run's live region, never timeline entries, Replay or restricted Steps. No provider or GitHub write is needed.
- **Keyboard.** [keyboard.py](../scripts/keyboard.py) drives the Run inspector, reviewer view, bottom panel and editor inspector tabs with the arrow keys, Home and End. It also tabs through the dashboard, the editor and a Run in the light theme. Every stop needs a visible outline with 3:1 contrast and a target of at least 24 × 24 px at 100% zoom.

## Sensitivity and adjacent suites

On trusted source after the release builds, run `python3 -IB scripts/desktop_sensitivity.py "$image"` with the reviewed offline image directory. The exercise copies the release target and locked frontend dependencies into temporary storage. It rebuilds the test client with Save wired to Validate, restores and rebuilds it, then blocks only keyboard activation of New Workflow and restores it again. Only the test shell is relinked without Rust optimization to keep the proof inexpensive. Each trial drives the identical editor checks in a fresh namespace with a read-only image and no external network. A setup error cannot substitute for the expected checkpoint failure. The clone and targets are removed on exit. This separate maintainer exercise does not certify an Attempt.

For the installed visual group, see [Visual comparisons](visual-tests.md). For Firefox reference work, [canvas_preview.mjs](../scripts/canvas_preview.mjs) exposes `startPreview()`, `url(query)`, a private profile and `close()`. [preview.tsx](../desktop/src/preview.tsx) accepts file, select, view, run, focus and at. For installed views, [desktop_driver.py](../scripts/desktop_driver.py) provides `stage_test_desktop`, `Desktop(port, binary, driver_pid)`, `launch`, `click`, `key`, `evaluate` and `close`. Use the private bus and staged service lifecycle from [smoke.py](../scripts/smoke.py). For [performance](desktop-benchmark.md), keep `sh scripts/smoke.sh --benchmark` separate. [benchmark.py](../scripts/benchmark.py) owns startup, process-tree sampling and the 500-Step, 20-stream Watch workload. Journey duration is not performance evidence.

## Local evidence for #97

At `b997797`, with integration through `1f737bf`, the service validated the Workflow. Discovery matched the reviewed delivery (56), desktop (96), canvas (1) and installed (1) selections. These are focused measurements on a shared Linux machine. The two browser groups ran in separate disposable clones under bubblewrap with a read-only #91 image, private PID and network namespaces and the candidate's own release target. The service ran only in private test state. The image was supplied as a trusted fixture. The reserved service Command's combined image and SDK receipt check and the complete Workflow are separate integration exercises.

| Check | Result | Seconds |
| --- | --- | ---: |
| Desktop group, including React effects | 96/96 | 6.051 |
| Firefox canvas | 1/1, four checkpoints | 18.730 |
| Installed WebKitGTK, service, MCP and scripted Watch | 1/1, 17 checkpoints | 63.984 |
| Evidence and stress contract tests | 24/24 | 12.822 |

The first private release workspace build at the initial base took 410 seconds with four jobs and populated offline caches. The first automation build stopped at an unspecified plugin type. After typing the test plugin and merging the desktop evidence changes, the Vite bundle took 4.040 seconds. Warm optimized workspace and automation builds took 55.904 and 39.608 seconds with two jobs, excluding lock wait. The final integration merge after these builds changed test sources, inventory and documentation only. No successful combined cold time or benchmark result is claimed.

At `a19a720` the sensitivity exercise took 101.646 seconds including temporary copies and builds. Save wired to Validate failed on missing Saved (31.95 seconds), then passed after restoration (16.22 seconds). Ignoring keyboard activation failed on missing Create Workflow (25.88 seconds), then passed after restoration (15.16 seconds). Separate temporary derivatives of `1daec09` injected an uncaught error and an unhandled rejection. The runner returned 42 in 5.628 and 5.352 seconds respectively, with replay ID `91221f44bd74c364` and no injected text.

An earlier runner invocation at `dd03ad9` stopped with incomplete evidence (78). The original output did not identify the failed interaction. Reproduction with nested scratch exposed a race with asynchronous project choices appearing above Load Workflow. The editor now waits for the registered option before clicking. The runner retains the incomplete checkpoint name and rejects missing or duplicated checkpoints. A focused reproduction and the runner both passed at `7f0f8b7` before the final optimized measurement.

## Reload and JSON readiness

The manual Run at `7640e20` stopped after 30.489 seconds of the installed journey with exit 78. It completed Correction and did not reach the MCP checkpoint. That interval includes GitHub editing, the TypeScript Run, MCP authoring, a desktop save, a disk change and a reload. The last interaction before the checkpoint opens JSON and compares the complete reloaded definition. The earlier 25.954-second interruption retained no checkpoint. Neither recorded a traceback. Timing alone cannot establish a common cause.

A private diagnostic on the installed WebKit client reproduced a failure at **Reload → JSON**. While the service response is pending, the editor sets `inert` on its root. The JSON button stays visible and enabled. The old driver treated that as actionable and WebKit refused the click with `element not interactable`. The driver now checks the target’s ancestors for `inert` before dispatching a click. The complete JSON comparison remains mandatory.

To exercise the ordering in a disposable copy, use the staged release binaries and private service from [smoke.py](../scripts/smoke.py). Run the project, GitHub, TypeScript and [MCP](../scripts/mcp_smoke.py) exercises in order. After observing Changed on disk, suspend only the disposable service child with SIGSTOP. Click Reload and require a real `.ed-frame[inert]`. Request the JSON click while that state is present. Release the child with SIGCONT on the first WebDriver readiness result that blocks the action, and unconditionally in a finally block. Require one click, the changed description and exact definition equality. Never suspend an installed user service.

Twelve undelayed controls completed. Holding the reply reproduced the old failure on the first controlled trial. Five independent trials with the corrected driver each observed the pending reload, blocked the premature click and passed the full comparison. The controls and fault exercise used the same prebuilt desktop as the Gate and Failure proposals. These diagnostics cannot substitute for qualification. Incomplete installed interactions now retain a bounded caller filename and line when available. Only allowlisted script names and one to four digits can cross the launcher. Raw WebDriver responses, DOM, paths and credentials remain private.

## Writing steps that hold under load

- WebDriver aims a click, then sends it. If the page moves in between, the click lands elsewhere and a later step fails, often with `element not interactable`. After an action whose reply adds or moves content, wait for that content before clicking.
- Set fields with `app.fill`. WebDriver's clear does not reach React, which restores the old value at its next render.
- Wait for a picker's option with `app.saved_workflow`. Its label is visible before the list arrives.
- Scripted Watch servers must pass `ping_interval=None`. The desktop treats a Ping as a broken stream and reconnects, and the service never sends one.
