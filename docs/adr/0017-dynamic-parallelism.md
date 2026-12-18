# Run parallel branches over a collection

A workflow can create one parallel branch per item in a collection discovered at runtime, with a configurable concurrency limit. Each branch runs its own data, wait and agent steps from the same file and produces a result for downstream steps to collect and process. A branch never calls another workflow ([ADR 0025](0025-one-file-per-workflow.md)).

For example, a workflow can fetch issues labeled `ready-for-agent`, implement and review each issue independently with at most five agents active at once, then merge successful pull requests sequentially.

## Dependency-aware scheduling

Each item can declare dependencies on other items in the collection. The coordinator schedules a branch once all its prerequisites are satisfied and capacity is available. Independent branches can proceed while others wait.

Each dependency specifies the milestone it requires, such as implementation completed, pull request merged, or deployment verified. A branch waiting for a verified deployment remains blocked after the pull request merges.

## Branch failures

Workflow authors choose how the batch responds when a branch fails.

| Mode | Behavior |
| --- | --- |
| Continue independent branches (default) | Keep unaffected work running. Block branches that depend on an unmet milestone from the failed branch. |
| Fail fast | Stop the entire batch. |
| Pause all | Pause the batch for human intervention. |

After recovery, the coordinator rechecks dependencies and resumes eligible branches without repeating successful work.
