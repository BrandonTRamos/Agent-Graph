# Run a conditional Workflow

Copy the [example](../examples/review.workflow.json) to one of these locations.

| Scope | Directory |
| --- | --- |
| Global | `$XDG_CONFIG_HOME/agent-graph/workflows` or `~/.config/agent-graph/workflows` by default |
| Project | `.agent-graph/workflows` inside the repository |

Choose **Open Workflow**, select the scope, enter the absolute repository directory for Project, and enter `review.workflow.json`. Select **Load Workflow**, fill in the issue number and approval, and select **Start Workflow**. The review waits two seconds. True selects `ready`, false selects `fix`. This example uses local data and performs no delivery actions.

For a [registered repository](workspaces.md), use the same checkout root in the Project form. Each Run captures the current Workflow files, including uncommitted edits, and creates a private Workspace from the checked-out local branch tip. Retry keeps both the snapshot and the Workspace. The Projects panel's branch and retention controls apply to **Start project Run** only. Global Workflows and unregistered directories still support data and wait Steps without a Workspace. Managed Workspaces cannot serve as Project directories.

## Definition contract

Use the [shared JSON Schema](../workflow.schema.json) in your editor. A version 1 graph starts at the first Step. IDs are stable across edits and unique in the graph. Use the optional `layout`, Step `position` and Workflow, Step or connection `metadata` objects for presentation. The service preserves these on save.

- Declare `inputs` and each Step's `outputs` as JSON Schema objects with typed properties. List mandatory fields in `required`. The form uses titles, descriptions, defaults, enum options and numeric bounds. Enter arrays and objects as JSON. The service validates input before recording a Run.
- Each Step returns a `result` object after an optional `waitSeconds` delay. A field can be a literal or a complete reference such as `"{{ inputs.issue }}"` or `"{{ steps.review.outputs.ok }}"`. References retain their JSON types, including inside arrays and objects. Each result must satisfy its output schema before routing. A failure records an Attempt error and stops the Run.
- The service checks every path through the graph before launch. A skipped Step has no outputs. For optional or path-dependent fields supply a compatible JSON fallback, e.g. `{{ steps.review.outputs.findings ?? [] }}`, or guard the incoming connection with `"when": {"ref":"steps.review.outputs.findings","exists":true}`.
- `next` lists connections in priority order. The first matching condition wins. An equality condition can include a `fallback` for a missing value. A final connection without `when` is the default. No match ends the Run. Unreachable Steps and cycles are rejected.
- A Step may include an inline `prompt` or a `promptFile` ending in `.md`, and a `scriptFile` ending in `.ts`. Paths are relative to the Workflow directory. Symlinks and parent traversal are rejected. The service captures all referenced files at launch and expands references in Prompt text for inspection. This version runs data and wait Steps only. It does not start agents or execute scripts. Use non-sensitive data, as snapshots and activity persist locally.

## Local operations

Use the [local WebSocket](linux.md#public-local-protocol). A Global source is `{"file":"review.workflow.json"}`. Add `"project":"/absolute/repo"` for a Project Workflow.

| Operation | Request fields and result |
| --- | --- |
| `workflowSchema` | Returns the shared schema. |
| `loadWorkflow` | Pass `source`. Returns the validated `definition`, referenced `files` and the definition file's SHA-256 `revision`. |
| `validateWorkflow` | Pass `source` and the complete draft `definition`. Checks paths, referenced files, schemas and graph rules without saving or starting a Run. Returns `{"valid":true}` or the same error as save. |
| `saveWorkflow` | Pass `source` and the complete `definition`. Omit `revision` to create. For an update, send the last loaded revision. A conflict requires reloading and reconciling edits. Returns the same fields as load. |
| `startWorkflow` | Pass `source` and `inputs`. Include the loaded `revision` to reject a stale form. A new Run reads the current files. The response includes `run.snapshot`. |
| `watch` | Each `routed` event records `stepId`, the evaluated `conditions` with rules, values and matches, and `to` (null for an exit). Validated outputs appear on Attempts. |
| `retry` | Retry a failed or cancelled Run by ID. The Run reuses its original snapshot and completed Steps across service restarts. Start a new Run to apply edits. |
