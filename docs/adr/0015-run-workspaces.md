# Isolate code changes by run

By default, each run that modifies code gets its own private Git working tree and branch so concurrent runs can edit files independently. Sequential steps share the run's workspace unless the workflow explicitly assigns a different one.

| Workspace mode | Behavior |
| --- | --- |
| Isolated (default) | Create a new private working tree and branch for the run. |
| Existing branch | Start a private writable copy at the specified branch commit. The original branch stays unchanged. |
| Current workspace | Inspect a specified existing checkout read-only, including local changes. |

## Parallel agents

When multiple agents work on code in parallel, each agent that can modify code automatically receives a separate private working tree and branch. Read-only agents can share a workspace. An integration step combines the parallel branches into the run's parent branch before downstream steps use the combined changes.

## Integration conflicts

The integration step merges clean branches automatically and assigns conflicts to a designated resolution agent by default. It tests the combined changes and retries failed resolution attempts up to a configurable limit. If the conflict remains unresolved or the combined changes still fail validation, the run pauses for human intervention. Workflow authors can require manual conflict resolution from the outset.

## Workspace cleanup

By default, Agent Graph removes generated working trees and branches after a successful merge. It retains workspaces from failed or cancelled runs for seven days before considering them for cleanup. Users can configure these defaults and inspect, recover, or clean up retained working trees from the workspace management screen.

Automatic cleanup never removes pre-existing workspaces or branches. Uncommitted or unmerged work remains protected regardless of its age until the user explicitly discards it or it is safely merged.

## Implementation decision · private Git metadata

A modifying Run uses a standalone Git working tree initialized from the pinned branch commit. A linked worktree shares writable refs, configuration and object storage with the user's repository. Giving that metadata to a sandboxed writer would break isolation. The service therefore keeps the branch and all Git metadata private, including for Existing branch mode and parallel writers. Inspect these branches through Workspace management. Current checkout mode is an explicit desktop choice for read-only Workflows. It includes local files. Writers must use a private copy.

Cleanup can use a broker-confirmed merge for the exact reviewed head and target even when the local branch has not fetched a squash merge. The dirty, busy, extra-ref, hidden-index and unreachable-object checks still apply. No Workflow-supplied result or override counts as broker evidence.
