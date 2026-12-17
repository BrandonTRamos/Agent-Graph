# MVP2 — Agent Graph on macOS and iPhone

**Release outcome.** Start **Issue to PR** on a Mac, close the laptop, answer an agent from an iPhone, and approve a deployment after checking the exact commit. Return to Linux or macOS to inspect the same Run from start to finish. The Linux service remains the sole Coordinator and execution Host throughout.

## Problem Statement

My agents keep working when I leave my Linux machine, but a question or approval can stop delivery until I return. A short alert alone cannot tell me which change I would approve, whether both reviewers saw it, or whether another device has already answered. If my connection drops after I tap Approve, I need to know what actually happened before I act again.

I want to use my Mac for the full desktop experience and my phone for quick decisions. I need to keep my repositories, credentials and execution on Linux, limit which devices can connect, and cut off a lost device without disrupting work.

## Solution

Install the native macOS and iPhone clients and pair each once with the Linux service over Tailscale. Open the same projects, Workflows, Runs and pending decisions from any paired device. Use the Mac to design Workflows and diagnose failures. Use the phone to follow progress, inspect evidence, make focused edits and intervene. Every client gets the result of a decision from the Coordinator.

### Reference journey

| Moment | What the developer does | What confirms success |
| --- | --- | --- |
| At Linux | Enable remote access, pair the Mac by temporary code and scan a second invitation with the iPhone. | Two individually revocable devices appear. An unpaired device on the same network sees no project data. |
| At the Mac | Select a registered project, review the Workflow revision, supply the issue and target environment, and start a Run. Close the laptop. | Linux creates one Workspace and keeps executing. The phone shows the same Run and current Step. |
| On the phone | Open an agent question, inspect the failed assertion, and reply. Follow both reviewers through a split verdict and a fix. | The reply reaches the intended Agent Session once. Both reviewers reassess the new commit. The first round remains inspectable. |
| At the gate | Open the deployment alert, check the target, merged revision and evidence, and approve with biometrics enabled. Lose connectivity before the response. | After reconnecting, the phone shows the recorded decision or a still-pending gate. The protected operation runs at most once for that decision. |
| Back at a desktop | Open Replay, inspect the deployment result, then revoke the phone from Linux. | The timeline explains which device submitted each decision and which revision deployed. The Mac stays connected and the phone loses access. |

## User Stories

### Connect and manage devices

1. As a Host owner, I want remote access disabled until I enable it, so that my existing Linux installation stays private.
2. As a Host owner, I want setup to tell me whether the service is reachable over Tailscale, so that I can fix connectivity before pairing.
3. As an iPhone user, I want to scan a short-lived QR code, so that I can pair without typing a credential.
4. As a Mac user, I want to enter a temporary code with the Host address, so that I can pair without a camera.
5. As a Host owner, I want to verify the device and Host before confirming pairing, so that I know which device will control my work.
6. As a developer, I want pairing to survive app restarts and Linux reboots, so that I can reconnect without a separate Agent Graph account.
7. As a Host owner, I want a list of paired devices and their last contact, so that I can identify an obsolete or lost device.
8. As a Host owner, I want to revoke one device immediately, so that I can protect my projects while other clients continue working.
9. As a device owner, I want to forget a Host and remove local access material, so that I can retire a device safely.
10. As a Host owner, I want to disable all remote connections from Linux, so that I can return to local-only operation without stopping Runs.

### Prepare and start work

11. As a developer, I want to browse registered Linux projects and Global and Project Workflows, so that I can work without a second checkout.
12. As a Mac user, I want the desktop graph editor, validation and keyboard controls, so that I can author a complete Workflow remotely.
13. As an iPhone user, I want to change a Prompt, input value or Step setting in a focused form, so that I can make a small correction from my phone.
14. As a Workflow author, I want a warning when another client saved first, so that I can reconcile my changes without overwriting theirs.
15. As an operator, I want to see the selected project, revision, typed inputs, Workspace and Host before launch, so that I can catch a wrong target.
16. As an operator, I want to start a Run on either device, so that I can begin work away from Linux.
17. As an approver, I want to see execution changes including nested Subworkflows and Prompts, so that I know exactly what I am authorizing.
18. As a developer, I want to distinguish a saved edit for future Runs from an Intervention in this Run, so that I never change an active Run by accident.

### Follow a Run

19. As an operator, I want pending decisions, active Runs and recent failures across projects on my dashboard, so that I know what needs attention first.
20. As an iPhone user, I want to pan, zoom and select Steps by touch, so that I can follow a large graph on a small screen.
21. As an iPhone user, I want to return from Step details to my selection and zoom position, so that I keep my place.
22. As a developer, I want to inspect waiting, skipped and failed Steps alongside active ones, so that I can explain the path a Run took.
23. As a developer, I want to read command output, agent activity, changes, inputs and outputs, so that I can investigate a failure away from my desk.
24. As a developer, I want to stop following new output and select an earlier Attempt or Iteration, so that incoming activity does not interrupt my investigation.
25. As a reviewer, I want to compare independent findings, outstanding verdicts and the pinned commit, so that I can tell why a Review Round advanced or repeated.
26. As a developer, I want to inspect a past Run at a chosen point in Replay, so that later edits and events cannot distort what I saw then.
27. As an operator, I want to distinguish a disconnected client from a stalled Run, so that I can diagnose the right problem.

### Respond and recover

28. As an operator, I want to pause, resume, retry or cancel a Run from either device, so that I can respond to changing conditions.
29. As a developer, I want to answer a question or redirect a supported Agent Session, so that the correct agent receives my instructions.
30. As an approver, I want to inspect the exact action, target, evidence and consequences before approving or rejecting it, so that I can make an informed decision.
31. As a device owner, I want to require Face ID or Touch ID for sensitive actions, so that possession of my unlocked device alone is insufficient.
32. As an operator, I want to see permitted recovery actions and record a reason for an Intervention, so that I can resolve a pause and explain the choice later.
33. As an operator, I want to know when another client already handled a request, so that I cannot answer a newer request by mistake.
34. As an operator, I want to recover the outcome of a submission after a dropped connection, so that I avoid duplicate Runs, messages or approvals.
35. As a developer, I want to close every client and reconnect after a service restart, so that I can rely on Linux to preserve progress and pending decisions.
36. As a Host owner, I want decisions attributed to the originating device in Run history, so that I can reconstruct what happened across clients.

### Receive alerts

37. As an operator, I want notifications for decisions, questions, outcomes and blocked work, so that I know when to return.
38. As an iPhone user, I want a private alert while the app is in the background, so that I can respond without keeping the graph open.
39. As an operator, I want per-Workflow event preferences, grouping and quiet hours on each device, so that I can manage interruptions independently.
40. As an operator, I want an alert to open the relevant Run, Step or Agent Session, so that I can check current evidence before acting.
41. As an operator, I want missed or delayed alerts reconciled against current decisions, so that I can find outstanding work even when notifications are unavailable.
42. As a privacy-conscious developer, I want lock-screen alerts to omit project and conversation details, so that nearby people cannot read sensitive information.

## Implementation Decisions

### One service and two ways to connect

- Keep the Rust and Tokio service on Linux responsible for scheduling, Git, Workspaces, provider processes, credentials, recovery and durable SQLite state. Neither Apple client needs a checkout, provider CLI or GitHub token. Existing Linux clients and MCP retain their local transport and permissions.
- Add an opt-in authenticated WebSocket listener bound only to the Host's Tailscale interface. Fail closed if that interface disappears. Keep local operation available without Tailscale. Separate control traffic from webhooks. Never fall back to a public or LAN listener.
- Reuse the public operations and Watch stream across transports. Authenticate the remote device and verify Host identity before returning any protected data. Negotiate compatible capabilities and show specific recovery guidance for an unreachable Host, revoked pairing or incompatible build.
- Preserve the existing local installation during upgrades, including Runs, trust decisions, grants and notification rules. Persist paired device identities, revocation state, notification subscriptions and remote request outcomes separately from Workflow definitions.

### Pairing and authority

- Initiate pairing from the Linux desktop. Offer a QR invitation and a manual Host address with a temporary code. Bind each invitation to one Host and one successful enrollment. Expire, cancel and rate-limit attempts. Show matching verification information on both ends and require the owner to confirm the named device on Linux.
- Give each paired device its own identity backed by a device-local key in platform secure storage. Keep keys and pairing codes out of the shared web interface, logs, Run history, notification payloads and Workflow files. Reject a changed Host identity until the owner pairs again.
- Explain before confirmation that a paired device can act as the human operator on registered projects, including editing Workflows, starting Runs and approving protected actions. Keep device enrollment, revocation, project registration, credential setup and changes to trust or MCP grants on Linux for MVP2. Enforce these limits on the service for every request and subscription.
- Revocation closes active streams, denies subsequent requests and retires notification routing for that device. Disabling remote access disconnects all remote clients while preserving pairings for later use. Forgetting a Host clears local keys, cached views and pending links. An offline device can be revoked from Linux independently.
- Preserve the distinction between a paired human client and an MCP agent. No agent permission can satisfy a Human Approval Gate. Keep revision checks, nested trust decisions, Execution Profiles, redaction and restricted evidence rules in force on every path.
- Offer optional Face ID or Touch ID on supported devices. When enabled, require fresh verification for a Run start, approval or rejection, cancellation, Intervention, execution-changing save or disabling the protection. Bind authorization to the intended action and target. Cancellation, failure or unavailable biometrics leave the action unapplied. Explain how to continue on Linux. Recheck the target after verification.

### Shared client behavior

- Use Tauri 2 with the shared React, TypeScript and React Flow interface. Keep transport, secure storage, biometrics, OS notifications and app lifecycle handling behind native client interfaces. Review the existing design studies and new pairing, offline and phone decision views before UI implementation.
- On macOS, retain the desktop dashboard, Workflow editor, Live and Replay canvas, inspector, Agent Sessions, keyboard navigation and saved layout. Resolve source files and Workspace references on Linux. Make the connected Host and connection state visible.
- On iPhone, lead with pending decisions and active Runs. Use a touch-friendly graph and full-screen Step details with a reliable return to the same selection, position and zoom. Support readable output, accessible controls, large text and clear action labels. Preserve reading position when events arrive.
- Use the shared schema, validation and revision checks for macOS editing and focused iPhone edits. Distinguish launch inputs from saved defaults. Preserve fields outside the edited selection. A conflicting save retains the user's draft and offers reload and comparison. New execution changes follow the Workflow's Trust Level. Existing Runs and retries retain their Run Snapshot.
- Display the current action, reason for waiting, Attempt, Iteration, Parallel Branch, Review Round and available evidence in context. Distinguish missing, restricted and empty data. Use the same point-in-time filtering for Replay on both clients. Replay is read-only.
- Offer only actions valid for the current state and Agent Provider. Tie responses to the exact Agent Session turn and approvals to the exact pending decision and revision. Show the affected target and consequences before confirmation. Support the existing paused-Run choices, including Loop extensions, instructions, output overrides and branch selection where permitted. Record the device, reason and outcome of each Intervention.

### Disconnects and concurrent actions

- Restore Watch from the last applied event sequence after sleep, network changes or service restart. Reconcile with the authoritative snapshot, discard duplicates and refresh from a complete snapshot if continuity cannot be established. Keep selections where possible. Never present cached state as current.
- Disable submissions while offline. Preserve unsent drafts separately from submitted requests. On return, revalidate the current revision, decision, Attempt or turn before allowing a new submission. Never automatically send a draft.
- Give each remote mutation a stable request identity scoped to its device. Persist enough information to recover the original result after a lost reply or restart. Reject reuse with different contents. Distinct intentional launches remain distinct Runs under the existing Overlap Policy.
- Serialize competing decisions at the Coordinator. Only the first valid response can settle a pending request. Other clients see the recorded result or a conflict and refreshed state. Show an unresolved outcome explicitly while reconciling. Never automatically repeat a side effect whose outcome is unknown.

### Notifications

- Reuse event categories for approvals, agent questions, Run and deployment success or failure, rate limits, authentication issues, stalls and configured thresholds. Honor per-device, per-Workflow preferences, grouping and local quiet hours. Keep outstanding decisions discoverable regardless of alert settings.
- Support native macOS alerts and iPhone alerts while the app is backgrounded. For the private release, use opt-in outbound [Apple Push Notification service delivery](https://developer.apple.com/documentation/usernotifications/setting-up-a-remote-notification-server) from Linux with operator-provisioned credentials for the signed app. Document setup and credential rotation. Never bundle a shared provider key with a release.
- Send generic alert text and an opaque destination reference only. Fetch permitted detail over the authenticated private connection when opened. A tap navigates without authorizing any action. If a request expired or was handled elsewhere, show the current result. If offline, offer reconnect. If revoked, withhold detail.
- Refresh device registrations, retire invalid tokens and deduplicate alerts across live updates, push and reconnect. Distinguish delivery setup failures from Run failures. If permission is denied or push is unavailable, explain the limitation and keep the in-app inbox usable. Delivery never determines whether a Run advances.

## Testing Decisions

**Primary automated boundary.** Drive the running Linux service through public operations and Watch from a local client and multiple authenticated remote clients. Exercise the real pairing, authorization, Workflow, Run, Agent Session, recovery and notification behavior. Assert replies, visible history, received alerts and observable effects in Git or a test integration. Avoid assertions about private functions, call order or database layout.

Extend the MVP1 service fixtures for approvals, MCP permissions, recovery, agent interactions, review and GitHub delivery. Use temporary persistent state, real disposable Git repositories, scripted providers, a simulated GitHub endpoint and a recording notification receiver. Control time and interrupt connections at observed events. Keep the default suite independent of Apple accounts, a live tailnet, paid agents and production credentials.

**Installed-device acceptance.** Follow the MVP1 installed desktop exercises and acceptance report. Use a real Mac and iPhone with signed builds against an installed Linux service over Tailscale. Verify native behavior directly, including enrollment, app suspension, network handoff, biometrics and notification delivery. Mark missing hardware, credentials or unobserved results as unverified.

### Release acceptance scenarios

| ID | Exercise | Required evidence |
| --- | --- | --- |
| B01 | Upgrade a working Linux installation, then enable and disable remote access. Remove Tailscale during a Run. | Existing history, settings, local desktop and MCP still work. Only the enabled private endpoint accepts remote connections. The Run continues. |
| B02 | Pair by QR and manual code. Try an unpaired peer, wrong Host, expired, cancelled and reused invitations, and repeated invalid attempts. | Both confirmed devices reconnect after reboot. Failed attempts expose no project data or authority. Repeated failures are limited. |
| B03 | Revoke the phone during Live monitoring. Try an old session, a new connection and a previously received link. Forget and pair again. | The old identity receives no further data or new alerts and cannot act. The Mac and Run continue. Fresh pairing creates a distinct identity. |
| B04 | Create and edit on macOS, edit a Prompt and Step on iPhone, then race a competing Linux save. | All clients see the accepted revision. Unrelated fields survive. The stale save preserves the draft without overwriting changes. Existing Runs retain the old snapshot. |
| B05 | Launch from each device with valid and invalid inputs. Change a nested Prompt, try a stale approval and attempt a human decision via MCP. | Invalid starts have no execution effect. The correct diff appears. A child gate requires its own human decision. Agent and stale submissions fail. |
| B06 | Run Issue to PR from macOS, close the laptop, answer on iPhone and follow a split review through repair and deployment. | One Linux Run contains the exact reply, both review rounds, passing checks, merged revision and matching deployment evidence. No client executes a Step. |
| B07 | Pause, resume, retry, intervene and cancel across devices. Exercise an unsupported session action and a superseded turn. | Valid changes appear on every client. Attempts stay distinct. The reason and device are recorded. Invalid actions have no effect. |
| B08 | Race approval against rejection and two replies to one question. Drop responses after accepting a start, message and approval. Restart the service. | Each contest has one accepted answer. Each lost response resolves to the original outcome or an explicit unresolved state. No duplicate Run, reply or protected effect occurs. |
| B09 | Lock the phone, switch networks, close all clients and reboot Linux at a pending gate. Reconnect with duplicate events and a gap in history. | Pending work and completed Steps survive. Clients show stale status until synchronized, converge on one timeline and submit no offline action. |
| B10 | Enable biometrics, cancel and fail verification, then succeed. Resolve the gate elsewhere during verification. Attempt Linux-only administration remotely. | No cancelled, failed, stale or unauthorized request changes state. One current verified decision succeeds. Linux recovery remains available. |
| B11 | Inspect a failed assertion, pan the phone graph, open both reviewers, pause scrolling and scrub Replay while new events arrive. | Selection and reading position survive navigation. Earlier Attempts remain inspectable. Replay reveals no future events. Restricted data and planted secrets stay hidden. |
| B12 | Trigger each alert category. Test quiet hours across midnight, grouping, denied permission, offline opening, delayed delivery and token renewal. | Preferences remain independent. Native alerts reach the Mac and backgrounded iPhone. No sensitive content appears. Opening shows the correct current context. Missed alerts leave decisions available. |
| B13 | Repeat the MVP1 workload of 500 Steps and 20 streams. Exercise Mac keyboard navigation and iPhone touch and large text. | Record launch, navigation, interaction latency, resource use and reconnect behavior per device. Verify usable controls and stable selection under load. Report Linux regressions against its existing targets separately. |

## Out of Scope

- Multiple execution Hosts, Mac builds, distributed Step scheduling and Coordinator failover belong to V3.
- Full graph construction and rewiring on iPhone, arbitrary remote shell access and general-purpose file synchronization.
- Public control endpoints, an Agent Graph cloud account or relay, team membership and a new role system.
- Offline execution, queued offline approvals, automatic resolution of conflicting edits and guaranteed push delivery.
- New Agent Providers, changes to Workflow execution semantics and changes to existing MCP permission levels.

## Further Notes

**Delivery order.** First prove private pairing and read-only monitoring of a Wait sample on both devices. Then prove one remote launch, one human decision and safe reconnection. Complete the shared editing and inspection experiences, notifications and the Issue to PR journey. Exercise revocation and competing actions throughout.

**Release evidence.** Publish installation, signing, pairing, notification setup and recovery instructions. Record the tested revisions, OS and device versions, network conditions, automated results, physical-device observations and outstanding gaps for B01–B13. Distinguish simulated delivery from a real test deployment. A reader should be able to reproduce the reference journey without production credentials.

**Design basis.** Continue MVP1 (GitHub issue #6) and ADRs 0002–0004, 0008, 0013, 0018 and 0020–0022. The private push setup and Linux-only administration are MVP2 design choices. This specification defines acceptance criteria and makes no claim that they have passed.
