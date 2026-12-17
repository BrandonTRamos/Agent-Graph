# Isolate code changes by run

By default, each run that modifies code gets its own Git worktree and branch so concurrent runs can edit files independently. Sequential steps share the run's workspace unless the workflow explicitly assigns a different one.

| Workspace mode | Behavior |
| --- | --- |
| Isolated (default) | Create a new worktree and branch for the run. |
| Existing branch | Continue work on a specified branch. |
| Current workspace | Work directly in a specified existing checkout. |

## Parallel agents

When multiple agents work on code in parallel, each agent that can modify code automatically receives a separate worktree and branch. Read-only agents can share a workspace. An integration step combines the parallel branches into the run's parent branch before downstream steps use the combined changes.

## Integration conflicts

The integration step merges clean branches automatically and assigns conflicts to a designated resolution agent by default. It tests the combined changes and retries failed resolution attempts up to a configurable limit. If the conflict remains unresolved or the combined changes still fail validation, the run pauses for human intervention. Workflow authors can require manual conflict resolution from the outset.

## Workspace cleanup

By default, Agent Graph removes generated worktrees and branches after a successful merge. It retains workspaces from failed or cancelled runs for seven days before considering them for cleanup. Users can configure these defaults and inspect, recover, or clean up retained worktrees from the workspace management screen.

Automatic cleanup never removes pre-existing workspaces or branches. Uncommitted or unmerged work remains protected regardless of its age until the user explicitly discards it or it is safely merged.
