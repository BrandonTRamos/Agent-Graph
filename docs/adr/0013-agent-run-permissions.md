# Separate agent run permissions from human approval

Any process running as the service user can start a saved workflow on the private socket without a credential. This includes local MCP agents. An agent start skips start review and leaves the approved revision unchanged. A supplied credential always selects its scoped permissions. Revoking it removes those permissions while the account retains local start access. A human approval gate always requires a person's approval, even when an agent can override outputs or choose a branch.

| Level | Permitted actions |
| --- | --- |
| Observe | Inspect run progress, logs, and outputs. |
| Operate | Observe, plus start, pause, resume, retry, and cancel runs. |
| Override | Operate, plus change loop limits, add instructions, override outputs, and select execution paths. |

No level lets an agent approve or bypass a human approval gate.

## Permission storage

The Agent Graph service stores trust levels and agent permissions separately from version-controlled workflow definitions. Only humans can change these settings. Importing a workflow assigns the default “Approve on change” level and carries over no permission grants. Editing a workflow file or committing repository changes cannot grant an agent additional permissions.

## Workflow authoring

Workflow authoring permissions are independent of run permissions. An authoring grant enables creating, editing, inspecting and validating workflows. Since agents can start edited workflows immediately, the service reserves changes to execution and replacement of referenced prompts in gated workflows for the desktop owner. The owner must also control direct filesystem access to workflow files.

## Workflow trust levels

Only a human can change a workflow's trust level. It governs desktop starts and automatic triggers. Agent permissions and human approval gates within the workflow still apply at every level.

| Trust level | Approval required to start |
| --- | --- |
| Trusted | None, including after edits. |
| Approve on change (default) | Once per revision that affects execution. |
| Approve every run | Before each run, even if the definition is unchanged. |

## Loops

A workflow is one file ([ADR 0025](0025-one-file-per-workflow.md)), so one approval covers every step, including the steps inside loops. A human gate or full access request on a step inside a loop asks on every pass that reaches it.

## Renewing approval

When a workflow requires approval, any change that affects execution requires fresh approval for the changed version. This includes graph logic, step configuration including loop bodies, prompts, and scripts. Changes limited to presentation, such as moving steps on the canvas or editing a display-only description, preserve approval.

Before requesting renewed approval, show a diff against the previously approved version. Include changes in referenced files even when the workflow file is unchanged.
