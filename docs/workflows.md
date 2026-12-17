# Run a conditional Workflow

For independent review of a Git commit, use [Multi-Agent Review](reviews.md).

For a registered checkout, choose **Open Workflow** and select a file under **Saved project workflows**. To try the sample, copy the [example](../examples/review.workflow.json) to one of these locations.

| Scope | Directory |
| --- | --- |
| Global | `$XDG_CONFIG_HOME/agent-graph/workflows` or `~/.config/agent-graph/workflows` by default |
| Project | `.agent-graph/workflows` inside the repository |

Choose **Open Workflow**, select the scope, enter the absolute repository directory for Project, and enter `review.workflow.json`. Select **Load Workflow**, fill in the issue number and approval, and select **Start Workflow**. On first launch inspect the execution changes, enter a reason and choose **Approve**. The review waits two seconds. True selects `ready`, false selects `fix`. This example uses local data and performs no delivery actions.

For a [registered repository](workspaces.md), use the same checkout root in the Project form. Each Run captures the current Workflow files, including uncommitted edits, and creates a private Workspace from the checked-out local branch tip. Retry keeps both the snapshot and the Workspace. Use the Projects panel for the Wait sample or the Open Workflow dialog for a Project Workflow to choose a checkout and retention. Global Workflows and unregistered directories still support data and wait Steps without a Workspace. Managed Workspaces cannot serve as Project directories.

See [Triggers and overlap policies](triggers.md) to schedule Runs, map events and inspect queued requests.

## Visual editor

1. Choose **Open Workflow**, select Global or Project and enter a filename ending in `.workflow.json`. Choose **New Workflow** for an empty canvas, or **Load Workflow** and **Edit Workflow** to change a file.
2. Select **Workflow** or click the background to name the Workflow and declare typed inputs. Add a **Data**, **Wait**, **Subworkflow**, **Loop** or [**Command**](commands.md) Step. Adding a Step after a selected Step with no routes connects them automatically. Deselect first to add an independent Step.
3. In **Setup**, set a name, optional delay and either inline Markdown or a path to an existing Markdown file. Type `{{` or use **Insert variable** to see typed suggestions. In **Outputs**, declare result fields. In **Inputs**, map those fields to literals or references. Use JSON for non-string literals.
4. Drag from a bottom port to a top port or click the two ports in sequence. Select a connection or open **Routes** to edit the destination, condition, fallback and priority. The service checks every path, including references that might be missing at a join.
5. Drag cards to move them. Use the same **Group** name on multiple Steps, then use the group heading to collapse or expand them. **Arrange Steps** lays out a graph by dependency. **JSON** previews the complete draft. Use the canvas toolbar for undo, redo, zoom and fit.
6. **Validate** checks the draft without writing it. **Save** (Ctrl+S) writes the definition. **Test run** opens the input form for the saved revision. **Start Workflow** starts a real Run with the usual service checks.

The editor checks open files for external changes. A stale save leaves your draft open and the newer file untouched. Copy any changes you want to keep from **JSON** before choosing **Reload** and confirming discard. New files use create-only saves.

Step positions are stored in `position.x` and `position.y`, membership in `position.editorGroup` and folded group names in `layout.collapsedGroups`. The editor computes missing coordinates for display without adding them to existing files. Grouping changes presentation only. Use the file to edit Parallel Branch internals or shared Markdown content.

## Definition contract

Use the [shared JSON Schema](../workflow.schema.json) in your editor. A version 1 graph starts at the first Step. IDs are stable across edits and unique in the graph. Use the optional `layout`, Step `position` and Workflow, Step or connection `metadata` objects for presentation. The service preserves these on save.

- Declare `inputs` and each Step's `outputs` as JSON Schema objects with typed properties. List mandatory fields in `required`. The form uses titles, descriptions, defaults, enum options and numeric bounds. Enter arrays and objects as JSON. The service validates input before recording a Run.
- A Data or Wait Step returns a `result` object after an optional `waitSeconds` delay. A field can be a literal or a complete reference such as `"{{ inputs.issue }}"` or `"{{ steps.review.outputs.ok }}"`. References retain their JSON types, including inside arrays and objects. Each result must satisfy its output schema before routing. A failure records an Attempt error and stops the Run.
- The service checks every path through the graph before launch. A skipped Step has no outputs. For optional or path-dependent fields supply a compatible JSON fallback, e.g. `{{ steps.review.outputs.findings ?? [] }}`, or guard the incoming connection with `"when": {"ref":"steps.review.outputs.findings","exists":true}`.
- `next` lists connections in priority order. The first matching condition wins. An equality condition can include a `fallback` for a missing value. A final connection without `when` is the default. No match ends the Run. Unreachable Steps and cycles are rejected.
- A Step may include an inline `prompt` or a `promptFile` ending in `.md`, and a `scriptFile` ending in `.ts`. Paths are relative to the Workflow directory. Symlinks and parent traversal are rejected. The service captures all referenced files at launch and expands references in Prompt text for inspection. An [Agent Step](agents.md) uses an explicit `agent` selection and a Prompt. A [Command Step](commands.md) runs its configured executable. Use a [TypeScript Step](scripts.md) for isolated transformations or scoped deployments. A Prompt or script reference on a data Step does not start an agent or execute TypeScript. Use non-sensitive data, as snapshots and activity persist locally.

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

## Trust and agent grants

In **Open Workflow**, load a Workflow and expand **Trust and grants**. The service stores settings in private local state keyed by the canonical project directory (or Global scope) and filename. A new source starts with **Approve on change** and no grants. Replacing a definition at the same path is an edit. Use **Reimport Workflow** when bringing a different Workflow to an existing path. Confirming resets trust, remembered authorizations and grants. Creating a new file through the service at a vacated path also resets access. Existing Runs keep their frozen content. New grants cannot access Runs from a prior import.

- **Approve on change** compares execution with the last approved revision. The diff includes referenced Prompt and script contents. Names, description, canvas position, layout and presentation metadata are ignored. Inputs are shown for each Run.
- **Approve every run** asks even when execution is unchanged.
- **Trusted** skips start review after edits. An authoring agent cannot change execution through the service on a Trusted Workflow containing a gate. Switch to a review policy for those edits.

A Step can specify `"approval": "Publish the verified build"`. Only reaching that Step requests a Human Approval Gate. Approval covers the pending Attempt. A retry that would start the Step again needs a fresh decision. The optional `"profile": "fullAccess"` requests separate authorization before starting a Step, even under Trusted. It applies to that Run unless remembered for the exact execution revision. Unrestricted host access can expose credentials and bypass Workflow controls.

Open **Needs attention** or **Inbox** to review a decision. Check the source, Step, inputs, frozen content and any execution changes. Enter a reason and choose **Approve** or **Reject**. Rejection fails the Run before that Step starts. Activity retains the actor, time, decision, outcome and reason. Cancelling withdraws a pending decision. Resume cannot satisfy it. Approval always executes the frozen snapshot, even if the files have since changed.

### Agent credentials

See [Connect a local MCP client](mcp.md) for setup and capability discovery.

Choose an agent name and grant authoring and Run access separately. Copy the one-time credential to a secure store. Send it in the WebSocket handshake as `Authorization: Bearer <credential>`. Reusing the name rotates the credential. Revocation also closes existing watches. Credentials are scoped to a single Workflow.

| Grant | Public operations |
| --- | --- |
| Authoring | Load, validate and save definitions independently of Run access. |
| Observe | Watch permitted Runs, decisions and history. The cursor is global. |
| Operate | Observe plus start, pause, resume, retry and cancel. |
| Override | Operate plus [bounded Step interventions](mcp.md#use-the-tools) and extending an exhausted Loop with a recorded reason. |

Only the desktop can call `access`, `setTrust` (`trust` is `onChange`, `everyRun` or `trusted`), `grant` (`label`, boolean `author`, `level` of `none`, `observe`, `operate` or `override`), `revoke` (`label`) or `reimport`. Each takes a `source`. Only `grant` returns a usable `token`. A paused Run with `authorization.pending` requires a desktop `decide` with the Run `id`, pending ID in `decision`, boolean `approve` and nonempty `reason`. Only a Full access approval can set `remember` to true. Each decision ID is single-use.

## Parallel Branches

Load [the delivery simulation](../examples/parallel.workflow.json) and start with the form defaults. Review the execution when prompted. Select **Delivery** on the execution graph. The API and docs branches run together. The UI branch waits through the API merge until `deploymentVerified`. Expand a branch for its reached milestones, Steps, Attempts and validated outputs. The example uses local timers and data. It performs no GitHub or deployment operations.

A parallel Step declares `parallel` in place of `result`. Supply a positive integer `concurrency` and one of two configurations.

- **Collection.** Use `collection` to reference a typed array from inputs or an earlier Step, such as `{{ steps.discover.outputs.issues }}`. Declare one list of `steps` shared by all items. Each item has a unique string `id` and optional `dependsOn`. Reference typed fields with `{{ item.ticket }}`. An empty collection joins immediately.
- **Fixed paths.** Supply `branches` instead. Each has an `id`, optional `dependsOn` and its own list of `steps`. For example, replace the example's entire `parallel` object with the following.

```json
{
  "concurrency": 2,
  "branches": [
    {
      "id": "api",
      "steps": [{
        "id": "verify", "waitSeconds": 3, "milestone": "deploymentVerified",
        "result": { "verifiedTicket": 10 },
        "outputs": { "type": "object", "properties": { "verifiedTicket": { "type": "integer" } } }
      }]
    },
    {
      "id": "ui",
      "dependsOn": [{ "branchId": "api", "milestone": "deploymentVerified" }],
      "steps": [{
        "id": "verify", "result": { "verifiedTicket": 11 },
        "outputs": { "type": "object", "properties": { "verifiedTicket": { "type": "integer" } } }
      }]
    }
  ]
}
```

Each path runs Data, Wait and Agent Steps in list order. Use `{{ path.implement.outputs.ticket }}` for earlier results in the same path, `{{ branch.id }}` for identity and `{{ branch.attempt }}` for the current Step's one-based Attempt number. Outer inputs and preceding Workflow Step outputs remain available.

A Step publishes its named milestone once its output passes validation. All dependencies must match exactly. Missing producers, missing milestones and cycles fail validation as soon as the items are known. Blocked branches consume no capacity. A ready branch starts when capacity permits.

The final Step of each path also validates against the join's `outputs.properties.results.items` schema as a row containing a string `id` and object `outputs`. The join publishes `{{ steps.delivery.outputs.results }}` in declaration or input order once all branches succeed. A partial batch never routes downstream.

| `failurePolicy` | On failure | Recovery |
| --- | --- | --- |
| `continueIndependent` (default) | Keep eligible branches moving. Block only unmet dependencies. Fail the Run after active and eligible work drains. | Retry failed paths. |
| `failFast` | Cancel active waits and stop scheduling immediately. | Retry failed and cancelled work. |
| `pauseAll` | Pause admission. Active waits may finish. | Resume to retry failed work and admit ready paths. |

Watch exposes `steps[].parallel.branches[]` with stable IDs, status, current Step index, Attempts, reached `milestones` and outstanding `waitingFor` pairs. Branch events carry `branchId`, `branchStepId` and `branchAttempt` alongside the parent Step and Attempt. A `milestoneReached` event identifies the milestone. Recovery preserves successful Steps and their milestones, including those in a partially completed path.

### Parallel Agent Steps

Start from a registered Project Workflow with a clean, committed Run Workspace. To try two writers, replace the delivery simulation’s `parallel` object with the following, set the join row’s `outputs` schema to accept a string `answer` and supply `[{"id":"api","ticket":10},{"id":"ui","ticket":11}]` as the issues input. Choose a model and effort available on your Host. Each Agent Session can incur provider usage.

```json
{
  "concurrency": 2,
  "collection": "{{ inputs.issues }}",
  "steps": [{
    "id": "edit",
    "profile": "developer",
    "agent": {"provider": "codex", "model": "gpt-6.3-astra", "effort": "high"},
    "prompt": "Create and commit a short note about ticket {{ item.ticket }} in ticket-{{ item.ticket }}.txt. Return the commit ID as answer.",
    "outputs": {"type": "object", "properties": {"answer": {"type": "string"}}, "required": ["answer"]}
  }],
  "integration": {
    "validation": {"argv": ["sh", "-ec", "test -s ticket-10.txt && test -s ticket-11.txt"], "timeoutSeconds": 60},
    "maxAttempts": 2
  }
}
```

Use the same inline Agent Step format in a fixed path. Each branch with Developer access gets its own generated branch and working tree from the pinned Run commit. Sequential Steps on that path share it. Read-only paths can share the Run Workspace. Dependencies order execution, while edits remain private until integration. Parallel sessions start fresh, require inline Prompts and run without interactive tool approvals. An unexpected question stops the Attempt. Use a sequential [Agent Step](agents.md) for interactive work. The service dispatches up to eight concurrent sessions per batch, within the configured limit.

Require `integration.validation` whenever any path includes a Developer. Commit all changes on the assigned branches. The service imports only committed Git history through isolated object packs (up to 64 MiB per pack), merges in declaration order and runs the [validation command](commands.md) with Developer access in a disposable checkout of the candidate commit. The Run branch advances only to the tested commit. Validation artifacts stay in the temporary checkout.

The first Developer’s provider, model and effort are the default resolver. Set `integration.resolver` to an explicit Agent selection such as `{"provider":"codex","model":"gpt-6.3-astra","effort":"high"}` or to `"manual"` to skip automated repairs. Conflict and validation repairs share a budget of `maxAttempts` fresh sessions (1–5, default 2). If the budget runs out, a resolver fails or manual repair is required, select the Step and inspect **Parallel Branches**. Check the status and paths. Finish and commit the merge or fix the failing check in the integration Workspace. For a dirty writer, first commit its changes on its assigned branch. Choose **Resume** to check the combined result again. Successful branches keep their outputs.

The Run retains private work after cancellation or failure under its [Workspace retention policy](workspaces.md). Recovering the Run protects all its checkouts. Cleanup requires each writer and integration commit to be present on the Run branch. The Run branch itself must be merged into the original local target before removal.

## Subworkflows and Loops

Copy [the child](../examples/pass.workflow.json) and [the parent](../examples/repeat.workflow.json) to the Global directory. Start the parent. Review the two execution revisions separately. The check requests a sixth pass, so the Run pauses after five. Select **Iterations** on the review Step, examine an earlier Prompt, then extend by one with a reason. The selected Iteration stays visible.

A reusable Workflow declares an object schema in `outputs` and maps its `result` at every normal exit. In the editor select **Workflow** to define these fields. Add **Subworkflow** for one invocation or **Loop** for a bounded series of invocations. Select Global or the parent’s own Project, enter the filename, and use **Load contract** to copy the child output schema and map its inputs. The service validates the mappings and the matching output schema before launch. The last successful invocation supplies the call Step's outputs.

The service resolves all calls before execution and rejects cycles. The nesting limit is 16 levels along any path, counting the root file and each Subworkflow call and inline Loop body. Load, validation and save reject a deeper definition and name the Step. Each call Step has a frozen entry in `snapshot.children`, keyed by Step ID and containing its own definition, files and children. A Project can use its own or Global definitions. Global definitions call other Global definitions. Trust is evaluated at invocation, including every pass through a Loop. Skipped calls request nothing. A nested approval displays the child's source, revision and inputs. The parent's approval diff includes execution changes in all dependencies.

A Loop uses the same condition format as a connection. Set `loop.until` to test a call output such as `steps.review.outputs.pass` or the one-based `loop.index`. In a Loop input mapping or stop condition, use `loop.previous.review.outputs.pass` to read the last invocation’s return value with a fallback for the first pass. After each successful pass the service tests the condition **before** enforcing `maxIterations` (default 5). Set `onLimit` to `pause` (default), `fail`, or `fallback` with a sibling Step ID in `loop.fallback`. A fallback receives the final validated outputs and takes precedence over ordinary connections.

Inside the child, `steps.check.outputs.pass` only reads the current pass. Use `{{ loop.previous.check.outputs.pass ?? 0 }}` for the immediately preceding pass. A skipped Step has no output, so use a fallback or an existence guard. The array `loop.history` contains completed passes in order, each with `index`, `steps` keyed by ID and the returned `outputs`. A standalone invocation has index 1 and empty history.

Watch exposes `steps[].iterations[]` with inputs, Steps, Attempts and outputs. Nested events retain a `callPath`. Each `loopEvaluated` event reports the rule, value, limit, outcome and reason. A paused Run exposes `loopPause`. To extend, send `{"op":"extendLoop","id":42,"decision":"42-loop-3","additional":1,"reason":"Verify the repair"}` using the actual Run and pause IDs. Only the desktop or an Override grant for this Run can extend it. The service records the actor, reason and new limit and resumes this Run with the same snapshot. Resume, retry and extension cannot satisfy pending human decisions.

### Inline Loops

A Loop Step can hold its body in `loop.steps` instead of calling another file. [Repair until approved](../examples/repair-loop.workflow.json) is one file this way.

```json
{
  "id": "fix",
  "loop": {
    "maxIterations": 5,
    "onLimit": "pause",
    "steps": [
      { "id": "implement", "…": "…", "next": [{ "to": "test" }] },
      { "id": "test", "…": "…", "recovery": { "testFailure": { "fallback": "fix" } }, "next": [{ "to": "review" }] },
      { "id": "review", "…": "…", "next": [{ "to": "fix", "when": { "ref": "steps.review.outputs.approved", "equals": false } }] }
    ]
  },
  "next": [{ "to": "pr" }]
}
```

A pass starts at the first body Step and follows routes among body Steps. A route or recovery fallback to the Loop's own ID ends the pass and requests another. A pass that ends any other way exits the Loop. There is no `until`. A counted Loop routes back while `loop.index` is below its count. A requested pass beyond `maxIterations` applies `onLimit` as above, and `extendLoop` works the same way. The `loop.fallback` route receives a final pass that asked for another. Validation follows only exits a Loop can take: when every pass routes back, Steps after the Loop are reached only through `loop.fallback`, and when no pass routes back, `loop.fallback` is never taken.

Body Steps read `inputs`, outputs of Steps before the Loop, earlier body Steps of the same pass, `loop.index`, `loop.previous.<bodyStepId>.outputs` and `loop.history`. There is no input mapping. Steps after the Loop read body Steps directly, such as `steps.review.outputs.reviewedHead`, and receive the final pass's values. A body Step skipped in the final pass has no outputs, so a later reference needs a guard or fallback unless every exit passes through it. Besides `loop`, the Loop Step holds only `id`, `name`, `position`, `metadata`, `approval` and `next`. Any other field, such as `outputs`, `result`, `subworkflow`, `recovery` or another kind of work like `command` or `agent`, is rejected with the Step named.

Step IDs are unique across the whole file, bodies included. Loops may nest, and `loop.*` always refers to the innermost Loop. Each body counts as one level toward the nesting limit above. A body Step routes only to Steps of the same body or to its Loop's ID. A Step outside a body routes to the Loop, never into it. Validation names the Step for each of these rules.

The file has one execution revision and one start review. Its approval diff includes body Steps, and presentation fields in a body need no review. A Human Approval Gate or Full access request on a body Step asks on every pass that reaches it. A remembered Full access decision still applies.

The service runs each pass as an anonymous child keyed by the Loop Step's ID, so `snapshot.children.<loopId>` holds the body and `steps[].iterations[]` holds the passes with their Steps and Attempts. Compared with a Subworkflow Loop:

- A pass has no `inputs` or `outputs`. A pass that requested another has `"repeat": true`. Rows in `loop.history` have `outputs: null`.
- The Loop Step's own Attempt returns `{}`.
- `loopEvaluated` has no `rule` or `value`. Its `reason` is "Pass routed back for another" or "Pass ended without routing back", or the usual limit reason.
- `loopPause.until` is `null`.
- `callPath` frames name the same file. The `routed` event that ends a pass has `to` set to the Loop's ID.

### Parallel calls

A Parallel Branch Step can use the normal `subworkflow` object and the child's declared output schema. Bind inputs from `item`, `branch.id`, `branch.attempt` and earlier `path.<id>.outputs`. The two reference roots distinguish the Parallel Branch identity from its Step outputs. Both are preserved for existing files. A milestone on the call is released only after child success and result validation. Use separate calls for merge and deployment verification. Milestone names alone confer no broker permission.

Waiting calls and independent Command, Agent and Review Steps inside Parallel Branch calls overlap up to the branch cap. Local workers share a durable batch claim and checkpoint each result separately in groups of up to eight. Each review has its own reviewer sessions. Decisions, broker operations, scripts and nested batches retain exclusive dispatch. An interactive question during concurrent provider work stops that session for inspection because the shared input queue cannot safely address it. Direct parallel agents still execute together. A child writer uses the Parallel Branch's private Workspace. Configure integration validation for writers. With no direct Developer agent, specify a resolver or resolve manually. Full access is unavailable in Parallel Branch calls.

## Implement an Agent Graph feature

Register the Agent-Graph checkout and configure a [GitHub Maintainer grant](github.md) for that exact path and `BrandonTRamos/Agent-Graph` without a release configuration. The [Developer SDK](commands.md) needs Node 22.24.0, npm, large build support and an offline cache at `/sdk/agent-graph-npm/_cacache`. To refresh it, run `npm --prefix desktop ci --ignore-scripts --no-audit --no-fund --cache="$PWD/target/desktop-cache"` with an empty cache and copy only the public registry cache directory `target/desktop-cache/_cacache` into the SDK's `agent-graph-npm` directory. Never export a personal cache.

Fast-forward local main before each run. Open **Agent Graph · Implement feature** (`implement-feature.workflow.json`), select an isolated Workspace from main and enter the feature and acceptance criteria. Review the execution before approving. The workflow uses the private branch and commit. Publication stops if GitHub main has moved.

Astra implements, the offline desktop build and delivery tests run, and Opus and Neon review the candidate. Only approved commits reach a PR. GitHub CI builds the native workspace, validates both workflow files and runs the hosted Linux test subset. Sandbox integration and graphical smoke tests still require the [Linux test host](linux.md). Failed checks and review findings feed back into the same PR, with a pause after four attempts. A successful **Agent Graph Linux** check and a fresh GitHub inspection are required for merge. The result includes the PR URL, reviewed commit and merge revision. Installation remains separate.
