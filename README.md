# Agent Graph

Agent Graph is a native application in development for coordinating coding agents, builds, reviews, and deployments. Users and agents edit the same workflow through a visual graph, version-controlled JSON files, or [MCP](docs/mcp.md). A persistent service keeps runs going when every client disconnects.

**[Build and install on Linux](docs/linux.md)** to try the first Workflow. Start a wait, close the app, and return to inspect the completed Run. You can also pause, resume, cancel and retry.

[Run Full verification](docs/workflows.md#full-verification) manually on a committed Agent Graph revision. **Implement feature** runs delivery, desktop and Rust unit tests before review.

[Run a conditional Workflow](docs/workflows.md) from a Global or Project definition with typed inputs and inspect the selected path.

Try [Issue to PR](docs/issue-to-pr.md) offline or configure the editable example for an approved test repository. Follow the tested commit through independent reviews, CI repair, merge and deployment verification.

The [glossary](GLOSSARY.md) defines the shared vocabulary, and the [architecture decisions](docs/adr/) record the design and its trade-offs.

Read the [MVP1 specification](docs/specs/mvp1.md) for the Linux release, from a GitHub issue through parallel review, CI, merge, and verified deployment. [Issue #6](https://github.com/BrandonTRamos/Agent-Graph/issues/6) tracks delivery. The [Linux acceptance report](docs/acceptance.md) records scenario results, desktop measurements and live GitHub delivery evidence.

## Check a change

Run [`scripts/quality`](docs/quality.md) before review. It checks the current working tree without editing it. Agent Graph Linux runs the same command on pull requests to main and pushes to main.

## Interactive design studies

[Browse the screenshot gallery and screen inventory](docs/design/README.md) or select a preview below to see it at full resolution.

| [Dashboard](docs/design/dashboard.html) | [Workflow editor](docs/design/workflow-editor.html) | [Step inspector](docs/design/step-inspector.html) |
| --- | --- | --- |
| [![Dashboard with two pending decisions and three active runs](docs/design/screenshots/dashboard.png)](docs/design/screenshots/dashboard.png) | [![Issue to PR graph with the Codex review selected](docs/design/screenshots/workflow-editor.png)](docs/design/screenshots/workflow-editor.png) | [![Codex and Claude Code reviewing the same commit](docs/design/screenshots/step-inspector.png)](docs/design/screenshots/step-inspector.png) |

Open the HTML files locally to try the mockups. Each uses simulated data and resets on reload. No action launches an agent or changes a repository.

## Release roadmap

### V1 — Linux desktop and execution service

Run workflows on a single Linux machine. The service owns execution and stores state in SQLite. The desktop app and authorized MCP clients can create workflows, start runs, inspect progress, and intervene within their permissions.

- **Author and monitor.** Edit graphs visually, through MCP, or in [workflow files](docs/adr/0005-shared-workflow-definition.md). Watch the live graph and interact with [Codex, Claude Code, and Antigravity CLI](docs/adr/0001-standalone-orchestration.md).
- **Inspect every step.** Select a step to see its current action, inputs, tool calls, logs, changes, outputs, and routing decisions. Compare retries and loop iterations in [Live and Replay](docs/adr/0021-shared-client-interface.md#step-inspection). Try the [interactive monitoring mockup](docs/design/step-inspector.html) with simulated data.
- **Run multiple reviewers.** Add a [Multi-Agent Review](docs/adr/0024-multi-agent-review.md) step to assign the same commit to independent agents. Follow both reviews at once, inspect each finding, and route the combined verdict to a [bounded repair Loop](docs/reviews.md#repair-until-approved) or the next delivery step.
- **Build, test, and deploy.** Use [command steps](docs/adr/0023-command-steps.md) to run scripts directly and pass results to later steps.
- **Coordinate work.** Combine [loops and conditions](docs/adr/0006-declarative-workflow-graphs.md) and [parallel branches with dependencies](docs/adr/0017-dynamic-parallelism.md) in [one file per workflow](docs/adr/0025-one-file-per-workflow.md). Isolate changes in [private Git working trees](docs/adr/0015-run-workspaces.md) and use [GitHub steps](docs/adr/0016-built-in-github-steps.md) for issues, pull requests, checks, and deployment monitoring.
- **Control and recover.** Enforce [permissions and approval gates](docs/adr/0013-agent-run-permissions.md) and [step execution profiles](docs/adr/0014-step-execution-profiles.md). Preserve [run snapshots](docs/adr/0008-immutable-run-snapshots.md), handle [retries](docs/adr/0018-step-failure-recovery.md), and [recover after a restart](docs/adr/0002-persistent-linux-service.md).

Review interface mockups before UI implementation. Validate the [selected stack](docs/adr/0022-technology-stack.md) against the [Linux performance targets](docs/adr/0021-shared-client-interface.md#linux-desktop-performance-targets).

### V2 — Remote access from macOS and iPhone

Pair native clients with the Linux service over [Tailscale](docs/adr/0020-private-connectivity.md). Users can start and monitor runs, receive notifications, answer agents, and intervene remotely. The [iPhone interface](docs/adr/0021-shared-client-interface.md#iphone-experience) prioritizes those tasks over full graph editing. Execution stays on Linux.

Read the [MVP2 specification](docs/specs/mvp2.md) for the Mac-to-iPhone handoff, device permissions, recovery after a lost connection and acceptance tests on real devices. [Issue #31](https://github.com/BrandonTRamos/Agent-Graph/issues/31) tracks delivery.

### V3 — Distributed execution

Manage [multiple independent hosts](docs/adr/0003-independent-execution-hosts.md) and schedule individual steps on different machines. For example, a Linux coordinator could send an Xcode build to a Mac. Each run retains [one coordinator](docs/adr/0004-one-coordinator-per-run.md) responsible for progress and recovery.

The design accounts for all three phases from V1. Each run identifies its coordinator and each step has an execution host, even when both are the same Linux machine.
