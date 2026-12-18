# MVP1 — Agent Graph on Linux

**Release outcome.** From a clean Linux installation, a developer can give Agent Graph a GitHub issue, close the desktop app, and return to inspect a tested, independently reviewed change, its pull request, and the deployment of the merged commit. A failure leaves evidence and a safe next action.

## Problem Statement

Today I have to move context between coding agents, terminals, Git worktrees, pull requests, and CI. When one reviewer asks for a fix, I have to remember which commit the other reviewer approved, send the evidence back to the implementer, and repeat the right checks. If I leave my machine or a process dies, I have to reconstruct what finished before I can safely continue.

I want to define that process once, let my agents maintain it, and see exactly why a Run advanced or stopped. I need to retain control over credentials, code changes, and actions that require my approval.

## Solution

Ship an installable Linux desktop app and an independent local service. A person in the visual editor and an authorized agent using MCP can create and operate the same version-controlled Workflow. The dashboard surfaces decisions first. The graph shows progress, and the inspector exposes the evidence for each decision.

### Reference Workflow — Issue to PR

Ship an editable example in one Workflow file using ordinary Steps and a **Multi-Agent Review** Step. The name matches the design studies. The delivery path continues through deployment verification.

| Phase | What the user sees | What allows progress |
| --- | --- | --- |
| Start | Select a repository, issue, base revision, test command and target environment. Inspect the proposed execution and any approval diff. | The service validates inputs, permissions and trust, then prepares an isolated Workspace. |
| Implement | An Agent Step reads the issue, edits code and records a candidate commit. | The candidate and its base are identifiable. Uncommitted changes cannot silently enter the reviewed diff. |
| Build and test | Command Steps stream output. A failed assertion links to its exact Attempt. | Passing checks advance. A test failure sends diagnostics to the fix path. |
| Review | Codex checks data isolation while Claude Code checks concurrency. Both see the same base and head in fresh, independent, read-only sessions. | Wait for both valid reports. Any change request routes attributed findings to the fix path. Both approvals advance. |
| Fix | The agent receives the failed assertion or review evidence. The graph shows the Iteration and remaining budget. | A changed candidate goes back through build, test and a fresh Review Round. Exhausting the Loop pauses for a decision by default. |
| Publish and check | Push the approved candidate, open a pull request, request configured reviews and follow CI. Show failing logs and pending requirements. | Only the current reviewed head can proceed. A fix updates the same pull request after retesting and fresh review. |
| Merge | Show the exact head, required GitHub checks and reviews, and any Human Approval Gate. | Recheck the head and requirements at merge. A changed head blocks the merge. Record the resulting merge revision. |
| Verify | Follow the GitHub Actions deployment for the selected environment and resulting revision. | Mark success only on matching deployment success. Surface failure, timeout or an unknown outcome separately. |

The example can use Antigravity CLI for implementation or fixes. Provider assignments, prompts, commands, conditions, approval gates and delivery Steps are editable. A user can also build a different Workflow from an empty canvas.

## User Stories

### Set up and author

1. As a developer, I want to install the desktop app and start the Linux service without T3 Code, so that my automation runs independently.
2. As a developer, I want to register several repositories and see provider and GitHub readiness, so that I can fix missing tools or sign-ins before a Run.
3. As a Workflow author, I want Global Workflows and Project Workflows, so that I can share a process while keeping repository-specific decisions under version control.
4. As a Workflow author, I want to add, connect, move, group, collapse and configure Steps visually, so that I can understand a large graph.
5. As a Workflow author, I want file, visual and MCP edits to preserve one another's settings and layout, so that I can switch editors safely.
6. As a Workflow author, I want inline and shared Markdown Prompts with a list of affected Workflows, so that I understand the impact of editing instructions.
7. As a Workflow author, I want typed input forms, output references, autocomplete and validation, so that I can catch missing values before execution.
8. As a Workflow author, I want inline Loops and isolated TypeScript computations in one file, so that I can repeat work while keeping routing visible.
9. As a Workflow author, I want conditions and bounded Loops with previous results, so that I can automate repeated fixes without running indefinitely.
10. As an authoring agent, I want to discover, inspect, create, edit and validate Workflows through MCP, so that I can prepare automation without permission to execute it.

### Start and coordinate work

11. As an operator, I want to start a Run from the desktop or MCP with validated inputs, so that both clients follow the same rules.
12. As an operator, I want schedules, GitHub events, webhooks and Workflow events with filters and mappings, so that routine work can begin unattended.
13. As an operator, I want to group overlapping requests by repository and issue, so that duplicate work follows my chosen policy.
14. As a developer, I want each Run to use a frozen definition, so that editing a shared Prompt or script cannot change work in flight.
15. As a developer, I want isolated branches and worktrees, so that concurrent changes leave my checkout intact.
16. As a developer, I want parallel writers to integrate and test their combined work, so that conflicts or regressions surface before delivery.
17. As a developer, I want to inspect and recover retained Workspaces, so that cancellation or failure cannot cost me unfinished work.
18. As a Workflow author, I want to branch over a collection with a concurrency limit and milestone dependencies, so that independent issues progress while dependent work waits.
19. As a Workflow author, I want to choose how branch failures affect the batch, so that I can contain failures or stop the entire Run.

### Implement, review and deliver

20. As a developer, I want to choose Codex, Claude Code or Antigravity CLI, model and supported reasoning effort per Step, so that I can use my installed subscriptions.
21. As a developer, I want fresh sessions by default and explicit session reuse, so that a fix can retain context while reviews remain independent.
22. As a developer, I want to follow tools and messages, answer questions, redirect or interrupt an agent, so that I can intervene during work.
23. As a developer, I want direct Command Steps with working directory, environment and timeout controls, so that builds, tests and deployment scripts have inspectable results.
24. As a reviewer, I want two agents visible together with separate timelines and findings, so that I can compare independent assessments of one commit.
25. As a Workflow author, I want to assign review specialties and combine reports by unanimity, adjudication or sequential critique, so that the decision matches the task.
26. As a developer, I want failed, malformed or stale reviews distinguished from requests for changes, so that only valid evidence drives a fix.
27. As a developer, I want a changed commit to invalidate prior approvals, so that an unreviewed revision cannot inherit a pass.
28. As a maintainer, I want GitHub Steps for issues, pull requests, checks, reviews and merges, so that routine delivery follows repository requirements.
29. As an operator, I want the merged revision and deployment environment verified together, so that an unrelated green deployment cannot complete my Run.

### Control access and recover

30. As a Host owner, I want to grant authoring and Run permissions separately, so that a monitoring agent cannot start work or rewrite a Workflow.
31. As a Host owner, I want trust settings and an execution diff covering referenced Prompts and scripts, so that I know what I am authorizing.
32. As a Host owner, I want every Human Approval Gate reserved for a person, so that an agent cannot authorize its own protected action.
33. As a Host owner, I want each Step restricted to specific resources and credentials, so that an agent or script cannot exceed its role.
34. As a Host owner, I want explicit control over Full access, so that even a trusted Workflow cannot silently gain unrestricted access.
35. As an operator, I want Runs to continue when clients disconnect and recover after reboot, so that I can leave work unattended.
36. As an operator, I want retries suited to the failure and verification of uncertain side effects, so that a timeout cannot create a second pull request or deployment.
37. As an operator, I want to pause, resume, retry or cancel work and record Interventions, so that I can resolve an exception without editing the original Run Snapshot.

### Understand what happened

38. As an operator, I want pending decisions, active Runs and recent failures across projects, so that I can prioritize my attention.
39. As an operator, I want to inspect any Step, including skipped or waiting Steps, so that I can explain why it ran or stayed blocked.
40. As a developer, I want timestamped output, data sources, diffs, artifacts and routing decisions beside the graph, so that I can trace a failure to the exact evidence.
41. As a developer, I want to select a past Attempt or Iteration while work continues, so that new output does not move my reading position.
42. As a developer, I want Replay to reconstruct what was known at a chosen instant, so that I can diagnose a decision without rerunning the Workflow.
43. As an operator, I want configurable notifications that open the relevant Step or conversation, so that I can respond quickly without constant monitoring.
44. As a desktop user, I want a responsive canvas, keyboard navigation and remembered panel layouts, so that large graphs and active agents remain manageable.

## Implementation Decisions

The numbers below refer to Agent Graph's architecture decisions. They establish the release contract. The reference Workflow is one configuration of that contract.

### Service and clients · ADRs 0001–0004, 0020, 0022

- A persistent Rust and Tokio service owns scheduling, process supervision, permissions, recovery and SQLite state. It starts after reboot. Each Run records one Coordinator and each Step records a Host. In MVP1 these are the same Linux machine.
- The Tauri 2 desktop app uses React, TypeScript and React Flow, subject to the performance checks below. Desktop and MCP use the same service operations and authorization decisions. WebSockets deliver live updates. A reconnect restores current state and missed activity without duplicating events.
- Expose every non-human Workflow and Run operation through MCP under the caller's grants, including Step details, history, outputs, pending decisions and supported session interactions. Return stable identifiers and actionable validation or denial reasons. Keep local control private. Poll GitHub by default. An explicitly enabled webhook receiver is separate from the control interface.
- Use local Codex, Claude Code and Antigravity CLI (`agy`) installations and existing sign-ins. Each provider reports available capabilities. Explain unavailable options before launch and distinguish unsupported activity from empty output. Never silently substitute a provider, model or permission level.

### Definitions and execution · ADRs 0005–0012, 0017, 0019, 0023

- One declarative `.workflow.json` definition and JSON Schema serve all editors. Preserve layout, prompts, links, references and conditions across round trips. Detect conflicting edits before overwriting a newer revision. Keep graph control flow declarative. Execute custom TypeScript only inside an isolated Step.
- Validate graph structure, explicit Loop boundaries, typed inputs and availability of referenced outputs before execution. Require a guard or compatible fallback wherever a path can omit a value. Validate each result before it reaches a consumer.
- Capture the Workflow file into the immutable Run Snapshot, including its Loop bodies and every referenced Prompt and custom script. A Workflow never calls another Workflow ([ADR 0025](../adr/0025-one-file-per-workflow.md)). Bind approval to the execution content captured for the Run. A retry of the original Run uses its snapshot. A new Run captures current definitions.
- Keep current, immediately previous and ordered historical Iteration outputs distinct. A skipped Step yields no current value. A retry creates a new Attempt within the same Iteration. Default to five Iterations. A normal exit on the fifth succeeds. A requested sixth pauses unless the author selected failure or a fallback branch.
- Manual, agent, scheduled, GitHub, webhook and Workflow event Triggers share input mapping, validation and authorization. Within each overlap group support parallel, queue, skip and replace. Replacement waits for safe cancellation.
- Support fixed branches and a branch per runtime collection item. Bound concurrency, collect attributed results and enforce each Dependency's milestone. By default continue independent branches and block unmet dependents. Also support fail fast and pause all. Reevaluate eligibility after recovery.
- Command Steps capture standard output, standard error, exit status, duration and timeout independently. Apply the configured Execution Profile to commands, scripts and tools launched by agents.

### Authority and recovery · ADRs 0002, 0008, 0013, 0014, 0018

| Authority | Allowed behavior |
| --- | --- |
| Authoring grant | Inspect, create, edit and validate definitions independently of Run control. |
| Observe | Read permitted Run state, logs and outputs. |
| Operate | Observe plus start, pause, resume, retry and cancel. |
| Override | Operate plus extend a Loop, add instructions, override outputs and choose a branch within the authorized bounds. |
| Human only | Grant permissions, set trust, authorize Full access and satisfy Human Approval Gates. |

- The service stores authority outside repository files. Imports start with **Approve on change** and no inherited grants. Also support **Trusted** and **Approve every run**. Show execution changes against the last approved revision, including referenced Prompt and script contents. Presentation-only edits retain approval.
- A Loop body is part of its file. One start review covers the whole file, bodies included. A Human Approval Gate or Full access request on a body Step asks on every pass that reaches it, and a pass that skips the Step requests nothing. An agent cannot satisfy or route around a required human decision through edits, overrides or retries.
- Enforce Read-only, Developer, Maintainer, Deployment and custom profiles with host restrictions on files, processes, tools, network and credentials. Block before launch if enforcement is unavailable. Full access requires explicit human authorization per Run unless remembered for the exact execution revision. Warn that unrestricted host access can reach resources outside workflow controls.
- Persist progress, outputs, timers, pending decisions, retry schedules and recorded Interventions. A pause prevents new work from starting and shows any still-running operations. Cancellation stops scheduling and reports external effects that remain. Neither action implies rollback.
- Reattach surviving sessions where possible. Verify interrupted writes against observable outcomes before repeating them. If the outcome stays unknown, pause for human intervention. Preserve completed work. Record the actor, action and reason for each Intervention without mutating the snapshot.
- Configure retry limits, delays and fallback branches by failure type. Back off on safe network retries, honor provider rate limits, request correction of invalid agent output, route failed tests to repair and pause on authentication failures.

### Workspaces, review and GitHub · ADRs 0015, 0016, 0024

- Default to one generated branch and private working tree per modifying Run. Allow explicit existing branches or current checkouts. Sequential Steps share their Workspace. Give each parallel writer a separate branch and private working tree. Read-only reviewers may share a pinned Workspace.
- Combine parallel edits before downstream use. Test the integration result. Send conflicts to the configured resolution agent with bounded retries, or request manual resolution. Pause if unresolved.
- Remove generated workspaces after successful merge when safe. Retain failed or cancelled work for seven days by default. Make retention configurable. Never automatically delete a pre-existing checkout, pre-existing branch, uncommitted work or unmerged work.
- Multi-Agent Review accepts repository, base, head, reviewer assignments and strategy. Retain each reviewer's identity, reviewed revision, verdict and findings with location, severity and evidence. Return the combined verdict, attributed findings and rationale. A missing, stale, malformed or failed report stays pending for recovery.
- Support independent unanimous review, specialization by area, a third adjudicator with recorded rationale and sequential critique with both reports retained. The example requires unanimous approval across two specialties. A new head always starts a new round. Internal approvals cannot satisfy required GitHub reviews.
- Built-in GitHub Steps read, create and update issues, create and update pull requests, monitor checks, fetch failure logs, request and inspect reviews, merge eligible pull requests and follow GitHub Actions deployments. Preserve links and revision identities across retries.

### Desktop experience · ADR 0021

- Use the reviewed dashboard, editor and inspector as visual references. Lead with pending decisions, active Runs and recent failures. Provide project navigation, tabs, split views, resizable panels, terminal and diagnostics, keyboard shortcuts and saved layout. Use a compact charcoal default theme with restrained accents and a light option.
- Share one canvas across Edit, Live and Replay. Live and Replay use the Run Snapshot. Keep the graph visible beside the selected Step. Identify its current action or wait reason, timestamps, duration, Host, Workspace, profile, branch, Loop pass, Iteration and Attempt.
- Show resolved inputs and sources, prompt, model, messages, tool calls and results, terminal output, diffs, artifacts, validated outputs, retry timing and evaluated routing conditions where available. Redact secrets before storing or broadcasting activity. Enforce access in every view and through MCP.
- Show concurrent reviewers together, including outstanding verdicts, commit and decision rule. Open either timeline and return to the combined view. Interleave events in Replay without revealing later results. Preserve selected history and scroll position when following is off.
- Configure notifications per Workflow with grouping, quiet hours and direct navigation. Cover approvals, questions, completion, failures, deployments, rate limits, sign-in problems, stalls and configured thresholds.

## Testing Decisions

**Primary boundary.** Drive the running service through its public operations and event stream. Use temporary real Git repositories, real local commands, isolated persistent state, scripted provider processes and a simulated GitHub endpoint. Assert what a client can observe and what actually changed in Git or the external system. Avoid assertions about internal call order, private functions or SQLite layout.

The repository currently has design studies and no application test suite. Reuse the studies' duplicate-export issue, failed assertion, two reviewers and split verdict as the first deterministic scenario. Use controlled time and explicit event checkpoints for retries, concurrency and crash tests.

### Release acceptance scenarios

| ID | Exercise | Required evidence |
| --- | --- | --- |
| A01 | Install on Linux, register a repository and launch from the desktop. Disconnect all clients during implementation. | The service continues. Reopening the app and observing through MCP show the same Run, history and current action. |
| A02 | Create via MCP, edit visually, edit the file, then reopen in both clients. Try an invalid reference, a call to another Workflow and a conflicting save. | Both clients preserve all unrelated fields and layout. Errors identify the affected Step or revision before execution or data loss. |
| A03 | Execute the example with a failing test, a fix, a passing test and two concurrent reviewers. Claude Code approves first. Codex requests changes. | Both sessions overlap on the same diff. No pull request opens. The next fix receives the attributed finding. Tests repeat and both reviewers reassess the new head. |
| A04 | Obtain two approvals, publish, then change the pull request head while CI is running. Deliver an outdated check result and a deployment for another revision. | Stale approvals and checks cannot authorize merge. After fresh review, passing requirements and any human gate, exactly one merge occurs. Only matching deployment success completes the Run. |
| A05 | Return missing, malformed and stale reports. Recover one reviewer, then exercise adjudicated and sequential strategies. | No invalid response counts as a verdict. Valid reports for the unchanged revision remain available. The strategy, individual evidence and combined rationale are inspectable. |
| A06 | Retry a failed Step, skip it on a later pass, exit on pass five and separately request pass six. | Attempts stay separate. Skipped output stays absent. The fifth exit succeeds. The overrun pauses, fails or follows the configured fallback. A human extension affects only that Run. |
| A07 | Change a Prompt used inside a Loop body after launch, restart, retry and start fresh. Repeat with a layout-only edit and a gate on a body Step. | The original retains its snapshot. A new execution change shows a diff. Layout preserves trust. The body gate asks on every pass that reaches it and on no other. |
| A08 | Exercise every permission level through MCP, including an author-only caller, edited gates and Override attempts. Deny host isolation and request Full access. | Unauthorized actions produce no protected effect. Enforced profiles block forbidden reads, writes, network and credentials. Only a person grants exceptions. Planted secrets never appear in history, logs or client output. |
| A09 | Stop the service during a pending gate, a retry delay and a successful remote write whose response was lost. Reboot and reconnect. | Pending decisions and timers survive. Reconciliation finds the existing write or pauses on uncertainty. No duplicate write or completed Step is repeated. |
| A10 | Run two parallel writers, force a conflict and fail integration tests. Cancel with dirty files and advance beyond retention. | Separate branches protect the original checkout. Downstream work waits for tested integration. Bounded recovery pauses safely. Unmerged and dirty work remains recoverable. |
| A11 | Trigger overlapping Runs from each source and process a batch with a concurrency cap, failed branch and deployment Dependency. | All sources enforce trust and overlap policy. The cap holds. Merge alone cannot release the deployment Dependency. Recovery resumes eligible work once. |
| A12 | Inspect a failed assertion, pause scrolling, switch reviewers and scrub Replay while new events arrive. | The inspector exposes exact evidence, routing and history without losing selection, leaking future events or changing execution. |
| A13 | Exercise a provider rate limit, expired login, command timeout, failed CI, rejected approval and failed deployment. | Each displays the cause, safe next action and relevant evidence. No failure is mistaken for success. A rejected gate cannot perform the protected action. |

### Integration and performance checks

- Run a small live contract test for **each** installed provider on a disposable repository. Record CLI version, sign-in readiness, selected model, streamed activity, structured result, cancellation and supported interaction or resume behavior. Report unavailable capabilities explicitly. A simulated provider pass cannot certify a real adapter.
- Exercise real issue-to-deployment delivery in a dedicated GitHub test repository and test environment. Retain the pull request, head, checks, merge revision and deployment result as evidence. Keep the default automated suite independent of paid sessions and production credentials.
- Test the installed desktop app for first launch, editing, side-by-side review, notifications, approval, keyboard navigation, saved layout and reconnect. Compare the critical states with the reviewed design studies.
- Benchmark the Linux desktop client separately from the service and provider processes. Record hardware, build, workload, sample count, results and regressions. Measure cold launch and idle use separately from navigation under a 500-Step graph and 20 concurrent agent streams.

| Client measure | Release target |
| --- | --- |
| Cold launch to usable dashboard | Under 2 seconds |
| Graph pan and zoom under load | 60 frames per second |
| Interaction to visible response under load | Under 100 ms |
| Idle memory | Under 200 MB |
| Idle CPU | Under 1% |

## Out of Scope

- macOS and iPhone clients, Tailscale connectivity, device pairing and biometric controls belong to V2.
- Multiple execution Hosts, remote Step placement and distributed scheduling belong to V3.
- A hosted Agent Graph control plane, a T3 Code dependency, additional provider adapters and the proposed standalone analytics screens are outside MVP1.

## Further Notes

**Definition of done.** A developer can install the release, complete the reference Workflow, inspect a failed and recovered Run, and reproduce A01–A13. Attach the service test results, real provider and GitHub evidence, desktop checks and measured performance report to the release review. The mockups and performance targets are design inputs. No runtime results have been measured yet.

**Delivery order.** First prove one persistent Run from issue to tested commit. Then close the two-reviewer fix loop and carry the reviewed revision through delivery. Exercise the same operations from MCP and the desktop throughout. Verify recovery, permissions and performance as each capability lands.
