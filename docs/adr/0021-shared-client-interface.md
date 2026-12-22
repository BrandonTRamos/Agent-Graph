# Share an interface across installable native clients

Agent Graph will use an installable native shell with a shared web interface for Linux, macOS, and iPhone, adapting layouts and controls to each platform. This reduces the work of maintaining separate editors while keeping responsive graph editing and live monitoring under load as requirements.

The [selected stack](0022-technology-stack.md) includes Tauri 2, React, TypeScript, and React Flow, subject to validation on Linux with a large graph and concurrent agent output. Measure client responsiveness and resource use separately from the workflow service and agent processes.

## Linux desktop performance targets

| Client metric | Target |
| --- | --- |
| Cold startup | Under 2 seconds |
| Graph panning and zooming | 60 frames per second |
| UI interaction latency | Under 100 milliseconds |
| Idle memory | Under 200 MB |
| Idle CPU | Under 1% |

Stress-test the client with a 500-step graph and 20 concurrent agent streams. Run performance regression tests throughout development. Record measured results separately from these targets.

## Shared graph canvas

One canvas supports three modes so users can follow the same graph from design through execution and diagnosis.

| Mode | Interaction |
| --- | --- |
| Edit | Drag, connect, configure, group, and collapse steps in the editable workflow. |
| Live | Follow active paths, loop counters, agent activity, and failures as a run progresses. |
| Replay | Scrub through a past run and inspect its state at a selected point in time. |

Live and Replay use the run snapshot so later edits do not change the graph shown for that run. Selecting a step opens a side panel with its configuration and, when available, its inputs, outputs, logs, and agent conversation.

### Step inspection

Every step is inspectable, including waiting, skipped, and failed steps. The graph gives an overview while the inspector answers what is happening, why it happened, and what happens next. Selecting a step keeps the graph in view on desktop. On iPhone, returning from the detail view restores the selected step and graph position.

- **Status and context.** Show the current action or reason for waiting, timestamps, duration, host, workspace, and execution profile. Identify the branch, loop iteration, and retry attempt where applicable.
- **Live activity.** Stream timestamped events. Expand an event to see the agent's messages, tool arguments and results, command output, exit status, or external check details as available. Allow users to stop following new events to read earlier entries without losing their place.
- **Data and changes.** Show resolved inputs and their sources, the prompt and model for agent steps, validated outputs, file diffs, artifacts, and links to relevant pull requests or checks. Respect access permissions and redact secrets in every view.
- **Decisions and recovery.** Explain the condition and values that selected a branch, a blocked dependency, the cause of failure, the next retry, or a pending approval. Distinguish unavailable information from an empty result.
- **History.** Keep each attempt and iteration separately selectable. In Replay, show only information known at the selected time. New activity must not change the user's selected attempt.

The [interactive mockup](../design/step-inspector.html) illustrates a failed test, a fix, a successful second pass, and [parallel code review](0024-multi-agent-review.md) using simulated data. A user should be able to trace the failure to the exact assertion and inspect the fix without leaving the run.

When reviews run in parallel, show both reviewers on the graph and their current actions together in the inspector. Users can open either reviewer's timeline, prompt, diff, and verdict, then return to the combined view. Show the pinned commit, outstanding verdicts, decision rule, and the reason for advancing or returning to the fix loop. Replay interleaves events from both sessions in time order.

## Desktop workspace

The default dashboard shows active runs across projects, pending decisions, and recent failures. A left sidebar organizes projects, workflows, active runs, and history. Center tabs hold graph canvases, dashboards, and agent conversations. The right inspector shows step configuration and execution details, and the bottom panel contains the terminal, logs, and diagnostics.

Users can resize and collapse panels, arrange split views, and navigate with keyboard shortcuts. The app remembers the layout across sessions.

T3 Code informs the interaction model. Agent Graph should have its own sleeker visual design, with clear hierarchy and minimal clutter around the active work.

## Visual direction

Use Linear, Raycast, and Apple as references for a compact, readable interface. The dark theme uses deep charcoal backgrounds, subtle differences between surfaces, fine borders, and restrained accents. Provide a light theme as well. A new installation follows the system setting until the user chooses a theme.

Keep workflow nodes compact and use crisp typography and deliberate spacing to make dense graphs easy to scan. Show contextual controls when relevant. Use smooth transitions and subtle animations to convey execution progress within the performance targets above.

Review design mockups before committing to the interface or implementing it.

## iPhone experience

Desktop is the primary workflow authoring environment. The initial iPhone interface prioritizes a dashboard of active runs and pending decisions, a touch-friendly graph viewer, live agent conversations, and terminal output.

Users can start, pause, resume, and cancel runs, approve actions, and send instructions from the phone. They can also edit prompts, inputs, and step settings. Full graph editing on iPhone is planned for a later release.

## Notifications

Desktop and iPhone clients support notifications for approval requests, agent questions, workflow completion or failure, deployment success or failure, provider rate limits, authentication issues, stalled runs, and configured thresholds being exceeded.

Users can choose events per workflow, set quiet hours, and group related notifications. Opening a notification takes the user directly to the relevant run, step, or agent conversation.
