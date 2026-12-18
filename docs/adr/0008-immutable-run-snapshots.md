# Freeze workflow definitions at the start of each run

Each run captures an immutable snapshot of the workflow definition, inline and referenced prompts, and custom scripts so edits cannot change an active run, even across loop iterations or recovery. Fresh runs capture the latest definitions. Run history retains the snapshot for inspection and for retrying a failed run with its original definitions.

Before the first step executes, the coordinator captures the workflow file, including its loop bodies, inline scripts, and referenced prompts and scripts, in the run's snapshot. Every loop pass uses that snapshot, even if the underlying files change during the run. A workflow never calls another workflow ([ADR 0025](0025-one-file-per-workflow.md)).

## Human intervention

When a run pauses for intervention, a user can extend a loop limit, add agent instructions, retry a step, override a step's output, choose the next branch, or cancel the run. The coordinator records each intervention in the run history and applies it only to that run. The workflow definition and the original run snapshot remain unchanged.
