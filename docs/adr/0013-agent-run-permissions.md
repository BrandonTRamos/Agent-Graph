# Separate agent run permissions from human approval

MCP agents have configurable run permissions so a monitoring agent can inspect a run without gaining control over its execution. A human approval gate always requires a person's approval, even when an agent can override outputs or choose a branch.

| Level | Permitted actions |
| --- | --- |
| Observe | Inspect run progress, logs, and outputs. |
| Operate | Observe, plus start, pause, resume, retry, and cancel runs. |
| Override | Operate, plus change loop limits, add instructions, override outputs, and select execution paths. |

No level lets an agent approve or bypass a human approval gate.

## Permission storage

The Agent Graph service stores trust levels and agent permissions separately from version-controlled workflow definitions. Only humans can change these settings. Importing a workflow assigns the default “Approve on change” level and carries over no permission grants. Editing a workflow file or committing repository changes cannot grant an agent additional permissions.

## Workflow authoring

Workflow authoring permissions are independent of run permissions. An agent can create, edit, inspect, and validate workflows without gaining permission to execute its changes. Execution can be restricted to previously approved versions, so editing a workflow to remove a gate does not authorize the edited version to run.

## Workflow trust levels

Only a human can change a workflow's trust level. It governs approval to start a run. Agent permissions and human approval gates within the workflow still apply at every level.

| Trust level | Approval required to start |
| --- | --- |
| Trusted | None, including after edits. |
| Approve on change (default) | Once per revision that affects execution. |
| Approve every run | Before each run, even if the definition is unchanged. |

## Nested workflows

The coordinator checks each subworkflow's own trust level when execution reaches the call, at every nesting depth. Parent approval cannot satisfy a child's approval requirement. A skipped branch triggers no child approval request. If a loop invokes an “Approve every run” subworkflow multiple times, each invocation requires fresh approval before it starts.

## Renewing approval

When a workflow requires approval, any change that affects execution requires fresh approval for the changed version. This includes graph logic, step configuration, prompts, scripts, and dependencies of nested subworkflows at every depth. Changes limited to presentation, such as moving steps on the canvas or editing a display-only description, preserve approval.

Before requesting renewed approval, show a diff against the previously approved version. Include changes in referenced files and nested workflows even when the parent workflow file is unchanged.
