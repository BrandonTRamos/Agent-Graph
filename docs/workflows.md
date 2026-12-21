# Run a conditional Workflow

For independent review of a Git commit, use [Multi-Agent Review](reviews.md).

The **Workflows** library lists Global files and files from [registered projects](workspaces.md). To try the sample, copy [review.workflow.json](../examples/review.workflow.json) to one of these locations.

| Scope | Directory |
| --- | --- |
| Global | `$XDG_CONFIG_HOME/agent-graph/workflows` or `~/.config/agent-graph/workflows` by default |
| Project | `.agent-graph/workflows` inside the repository |

Choose **Workflows** in the sidebar and select **Refresh** if you just copied the file. Find `review.workflow.json` under the correct scope and choose **Run**. Fill in the issue number and approval, then select **Start Workflow**. On first launch inspect the execution changes, enter a reason and choose **Approve**. The review waits two seconds. True selects `ready`, false selects `fix`. This example uses local data and performs no delivery actions.

To load a file manually, choose **Workflows** → **New Workflow**, even if the library is empty. Choose from **Saved project workflows** or select Global or Project, enter the filename and choose **Load Workflow**. For Project, enter the absolute repository directory, which can be an unregistered checkout. If you already have a Workflow open in the input form, **Change Workflow** returns to the file picker.

For a registered repository, use the same checkout root in the Project form. Each Run captures the current Workflow files, including uncommitted edits, and creates a private Workspace from the checked-out local branch tip. Retry keeps both the snapshot and the Workspace. Choose a checkout and retention under **Workspace options** in the Project Workflow input form or in **Projects** for the Wait sample. Global Workflows and unregistered directories still support data and wait Steps without a Workspace. Managed Workspaces cannot serve as Project directories.

See [Triggers and overlap policies](triggers.md) to schedule Runs, map events and inspect queued requests.

## Visual editor

1. In **Workflows**, choose **Edit** on an existing Workflow or **New Workflow** for an empty canvas. For a new file, select Global or Project, enter the repository directory for Project and a filename ending in `.workflow.json`, then choose **Create Workflow**. For a manually loaded file, choose **Edit Workflow** in the input form.
2. Select **Workflow**, the start pill or the background to name the Workflow and declare typed inputs. Select a card, then choose a Step kind in the library, or under **Add step** on the canvas in a narrow window, or drag it onto a card. The new Step goes after that card on its default route, inside the Loop when the card is in one. Deselect first to add an independent Step. A new Loop starts with one Data Step in its body. A new Review starts with two reviewers. Its decision rule sets how many run: two, or three for an adjudicated rule, where the third adjudicates. Changing the rule adds or removes the third.
3. In **Setup**, set a name, optional delay and either inline Markdown or a path to an existing Markdown file. Type `{{` or use **Insert variable** to see typed suggestions. In **Outputs**, declare result fields. In **Inputs**, map those fields to literals or references. Use JSON for non-string literals.
4. Drag from a bottom port to a top port or click the two ports in sequence. A connection adds a default route, so it starts only from a Step without one. It reaches another Step at the same level, or the first Step of a Loop at that level, and only when that Step does not already lead back and every Step still runs after each Step it reads from. While you connect, only those cards stay bright. Select a connection or open **Routes** to edit the destination, condition, label, fallback and priority. Removing a Step sends every route into it on to where it went, keeping each route's order and condition. The editor refuses a removal that would leave another Step unreachable or reading a Step that is gone, and removing the last Step of a Loop removes the Loop. The service checks every path, including references that might be missing at a join.
5. The canvas lays the Workflow out for you; cards do not move. Scroll to pan and hold Ctrl to zoom. **JSON** previews the complete draft. Use the canvas toolbar for undo, redo, zoom and fit.
6. **Validate** checks the draft without writing it. **Save** (Ctrl+S) writes the definition. **Test run** opens the input form for the saved revision. **Start Workflow** starts a real Run with the usual service checks.

The editor checks open files for external changes. A stale save leaves your draft open and the newer file untouched. Copy any changes you want to keep from **JSON** before choosing **Reload** and confirming discard. New files use create-only saves.

### How the canvas reads

The canvas is derived from the definition every time. Nothing in the file exists to make it legible, and the layout is automatic and the same on every machine.

- A mint pill at the top names the first Trigger, such as **Issue selected** for a manual Trigger with the ID `issueSelected`, or **Manual start**.
- Each Step is a card titled with its name, with one line of facts below it: `Claude · Sonnet 4.5`, `Codex · Read-only` for a read-only agent, the command a person would type such as `npm test`, `GitHub · main`, `Wait · 30 s`, `Data` or `Script`. The Step's description appears only in the inspector.
- A Loop has no card. Its body sits in the main column. Every route back to the Loop draws one dashed amber return path on a rail to the right, with one tag such as **↺ Fix · 5×**, the Loop name and its maximum passes. Select the tag to edit the name, maximum passes and limit behavior. Give a Loop a short name so its tag reads well.
- A Review shows one card per reviewer side by side, titled after the provider, joining in a decision card such as `Unanimous · 2 inputs`. Select a reviewer to edit it, or the decision card to edit the review rule.
- A Parallel Step shows a card for the Step, then one column per path. The Steps of a collection, which run once per item, are drawn as stacked cards. Select a path card to edit that Step's name, delay, Agent settings, prompt, inputs and outputs. With a path card selected, the library adds a Data, Wait or Agent Step into that path. A Step added last returns the path's result, so it declares the same outputs and passes on the previous Step's values. The editor keeps at least one Step in each path and never removes a Step a later one reads.
- Lines carry no labels, except a conditional route that goes forward. Its label is the route's `metadata.label` or is derived from the condition. A route toward a positive outcome such as **Approved** is green.
- A tall Workflow opens at its top at a readable zoom, never below 75%, and scrolls. A wide one opens with its start in view; arrows on the canvas edges show where more lies and move it sideways, as does Shift with the scroll wheel.

Saved files may still hold `position`, `metadata.internal` or `layout` from earlier editors. The editor keeps them on save but no longer reads or writes them. Use the file to edit a path's milestones, dependencies and the Parallel Step's own settings, or shared Markdown content.

## Definition contract

Use the [shared JSON Schema](../workflow.schema.json) in your editor. A version 1 graph starts at the first Step. IDs are stable across edits and unique in the graph. Use Workflow, Step or connection `metadata` for descriptions and route labels. The service preserves `metadata` and the legacy `layout` and Step `position` objects on save.

- Declare `inputs` and each Step's `outputs` as JSON Schema objects with typed properties. List mandatory fields in `required`. The form uses titles, descriptions, defaults, enum options and numeric bounds. Enter arrays and objects as JSON. The service validates input before recording a Run.
- A Step does one kind of work, named by exactly one of `review`, `agent`, `typescript`, `github`, `command`, `loop`, `parallel` or `result`. Validation names a Step that declares two.
- A Data or Wait Step returns a `result` object after an optional `waitSeconds` delay. A field can be a literal or a complete reference such as `"{{ inputs.issue }}"` or `"{{ steps.review.outputs.ok }}"`. References retain their JSON types, including inside arrays and objects. Each result must satisfy its output schema before routing. A failure records an Attempt error and stops the Run.
- The service checks every path through the graph before launch. A skipped Step has no outputs. For optional or path-dependent fields supply a compatible JSON fallback, e.g. `{{ steps.review.outputs.findings ?? [] }}`, or guard the incoming connection with `"when": {"ref":"steps.review.outputs.findings","exists":true}`.
- `next` lists connections in priority order. The first matching condition wins. An equality condition can include a `fallback` for a missing value. A final connection without `when` is the default. No match ends the Run. Unreachable Steps and cycles are rejected.
- A Step may include an inline `prompt` or a `promptFile` ending in `.md`. A [TypeScript Step](scripts.md) holds its source inline in `script` or names a `scriptFile` ending in `.ts`. Paths are relative to the Workflow directory. Symlinks and parent traversal are rejected. The service captures all referenced files at launch and expands references in Prompt text for inspection. An [Agent Step](agents.md) uses an explicit `agent` selection and a Prompt. A [Command Step](commands.md) runs its configured executable. Use a [TypeScript Step](scripts.md) for isolated transformations or scoped deployments. A Prompt or script reference on a data Step does not start an agent or execute TypeScript. Use non-sensitive data, as snapshots and activity persist locally.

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

Agents on the same Linux account can [start a Workflow over MCP](mcp.md) without a credential. Direct agent starts and named agent Triggers skip start review, including after edits and under **Approve every run**. They leave the approved revision unchanged. Step gates, Full access checks and integration permissions still apply.

The following start policies apply to desktop starts and automatic Triggers. In **Workflows**, choose **Access** on the Workflow card. You can also expand **Trust and grants** in the input form after choosing **Run**. The service stores settings in private local state keyed by the canonical project directory (or Global scope) and filename. A new source starts with **Approve on change** and no grants. Replacing a definition at the same path is an edit. Use **Reimport Workflow** when bringing a different Workflow to an existing path. Confirming resets trust, remembered authorizations and grants. Creating a new file through the service at a vacated path also resets access. Existing Runs keep their frozen content. New grants cannot access Runs from a prior import.

- **Approve on change** compares execution with the last approved revision. The diff includes referenced Prompt and script contents. Names, description, canvas position, layout and presentation metadata are ignored. Inputs are shown for each Run.
- **Approve every run** asks even when execution is unchanged.
- **Trusted** skips start review after edits.

A Step can specify `"approval": "Publish the verified build"`. Only reaching that Step requests a Human Approval Gate. Approval covers the pending Attempt. A retry that would start the Step again needs a fresh decision. The optional `"profile": "fullAccess"` requests separate authorization before starting a Step, even under Trusted. It applies to that Run unless remembered for the exact execution revision. Unrestricted host access can expose credentials and bypass Workflow controls.

Open **Needs attention** or **Inbox** to review a decision. The panel names the paused Run, what changed and what each choice does. **Technical details** holds the source, Step ID, revision, inputs and frozen files. Enter a reason, then approve or reject. Rejection fails the Run before that Step starts. Activity retains the actor, time, decision, outcome and reason. Cancelling withdraws a pending decision. Resume cannot satisfy it. Approval always executes the frozen snapshot, even if the files have since changed.

### Agent credentials

See [Connect a local MCP client](mcp.md) for setup and capability discovery.

For editing, observation or Run controls, choose an agent name and grant authoring and Run access separately. Only the owner can change execution or replace referenced Prompts through the service on a Workflow containing a gate, under any trust policy. Copy the one-time credential to a secure store. Send it in the WebSocket handshake as `Authorization: Bearer <credential>`. Reusing the name rotates the credential. Revocation also closes existing watches. Credentials are scoped to a single Workflow.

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

## Loops

A Workflow is one file. It never calls another Workflow. To repeat work, add a **Loop** and put the Steps to repeat in its body, `loop.steps`. [Repeat check](../examples/repeat.workflow.json) and [Repair until approved](../examples/repair-loop.workflow.json) are examples.

Copy [Repeat check](../examples/repeat.workflow.json) to the Global directory and start it. Review the execution. The check requests a sixth pass, so the Run pauses after five. Select **Iterations** on the Loop, examine an earlier pass, then extend by one with a reason. The selected Iteration stays visible.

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

A pass starts at the first body Step and follows routes among body Steps. A route or recovery fallback to the Loop's own ID ends the pass and requests another. A pass that ends any other way exits the Loop. A counted Loop routes back while `loop.index` is below its count. `maxIterations` defaults to 5. A requested pass beyond it applies `onLimit`: `pause` (default), `fail`, or `fallback` with a sibling Step ID in `loop.fallback`. The fallback route receives a final pass that asked for another and takes precedence over ordinary connections. Validation follows only exits a Loop can take: when every pass routes back, Steps after the Loop are reached only through `loop.fallback`, and when no pass routes back, `loop.fallback` is never taken.

Body Steps read `inputs`, outputs of Steps before the Loop, earlier body Steps of the same pass, `loop.index`, `loop.previous.<bodyStepId>.outputs` and `loop.history`. `loop.previous` holds only the immediately preceding pass, so use a fallback such as `{{ loop.previous.check.outputs.pass ?? 0 }}` for the first pass or a Step the previous pass skipped. `loop.history` lists completed passes in order, each with `index` and `steps` keyed by ID. Steps after the Loop read body Steps directly, such as `steps.review.outputs.reviewedHead`, and receive the final pass's values. A body Step skipped in the final pass has no outputs, so a later reference needs a guard or fallback unless every exit passes through it.

Besides `loop`, the Loop Step holds only `id`, `name`, `position`, `metadata`, `approval` and `next`. Any other field, such as `outputs`, `result`, `recovery` or another kind of work like `command` or `agent`, is rejected with the Step named. A Loop has no `until`; route back to the Loop instead.

Step IDs are unique across the whole file, bodies included. Loops may nest, and `loop.*` always refers to the innermost Loop. The nesting limit is 16 levels along any path, counting the root file and each Loop body. A body Step routes only to Steps of the same body or to its Loop's ID. A Step outside a body routes to the Loop, never into it. Validation names the Step for each of these rules.

The file has one execution revision and at most one start review. Its approval diff includes body Steps, and presentation fields in a body need no review. A Human Approval Gate or Full access request on a body Step asks on every pass that reaches it. A remembered Full access decision still applies.

The service runs each pass as a child keyed by the Loop Step's ID, so `snapshot.children.<loopId>` holds the body and `steps[].iterations[]` holds the passes with their Steps and Attempts. A pass that requested another has `"repeat": true`. The Loop Step's own Attempt returns `{}`. Body events carry a `callPath` naming the same file. The `routed` event that ends a pass has `to` set to the Loop's ID. Each `loopEvaluated` event reports the limit, outcome and reason: "Pass routed back for another", "Pass ended without routing back", or the limit reason. A paused Run exposes `loopPause`. To extend, send `{"op":"extendLoop","id":42,"decision":"42-loop-3","additional":1,"reason":"Verify the repair"}` using the actual Run and pause IDs. Only the desktop or an Override grant for this Run can extend it. The service records the actor, reason and new limit and resumes this Run with the same snapshot. Resume, retry and extension cannot satisfy pending human decisions.

A file that still names another Workflow in a Step or Parallel path is rejected with a message that names the Step and asks you to inline its Steps. A file that calls none keeps its execution revision and approval. When the service loads its state, it fails each unfinished Run that calls another Workflow, drops its queued work and keeps its events and evidence. Such a Run still lists and opens, refuses every action, and names the Step; start a new Run instead.

## Implement an Agent Graph feature

Register the Agent-Graph checkout and configure a [GitHub Maintainer grant](github.md) for that exact path and `BrandonTRamos/Agent-Graph` without a release configuration. Stage and test the [offline quality SDK](quality.md#offline-developer-sdk) before enabling delivery. The Host needs the GCC and SDK bundles and large build support. Missing components stop delivery. Follow the setup diagnostic and fix the Host before starting another Run.

Fast-forward local main before each run. In **Workflows**, choose **Run** on **Agent Graph · Implement feature** (`implement-feature.workflow.json`), select an isolated Workspace from main and enter the feature and acceptance criteria. Review the execution before approving. The workflow uses the private branch and commit. Publication stops if GitHub main has moved.

**Check branch** publishes only from a branch of the generated form, `agent-graph/run-` followed by 16 letters or digits. A Step cannot see the Workspace mode, so this is the evidence of an isolated Run: an existing local branch given such a name and selected as the Workspace branch would also pass. Always start the delivery with an isolated Workspace.

Astra must commit a new descendant on each pass. **Check quality** runs `scripts/quality-offline` in the Developer profile. **Build app** reuses the locked install to bundle the frontend. **Run tests** runs the delivery guards and desktop regressions, then the Rust unit tests in the service binary and shared API library. All must pass before Review. Only [Full verification](#full-verification) runs the integration suites, generated campaigns, concurrent stress, installed journeys, visual comparisons and benchmark in the app. Each Command checks the reported HEAD and clean tree before and after work, including on failure. Opus and Neon then review the tested commit independently.

The implementation loop runs the full quality check once on each candidate. Use focused tests while editing. A confirmed quality finding, a failed build or a failed test returns feedback to Astra. **Prepare pass** carries the PR forward and sends only the failed local Command’s diagnostic excerpt (up to 4,096 characters) to the next implementation attempt. Successful local logs stay in the Run. Review findings and CI feedback travel separately. Setup failures, interrupted checks, incomplete evidence, a dirty tree or a changed commit stop the Run before Review. See [delivery verification](quality.md#delivery-verification) for the evidence contract and disposable tests.

Only approved commits reach a PR. GitHub CI builds the native workspace, validates the workflow file and runs the hosted Linux test subset. Sandbox integration and graphical smoke tests still require the [Linux test host](linux.md). Failed checks and review findings feed back into the same PR, with a pause after four attempts. **Check CI** names **Agent Graph Linux** in `requiredChecks`, so only a successful run of that job from this repository's Actions on the reviewed commit ends the pass, and a fresh GitHub inspection is required for merge. The result includes the PR URL, reviewed commit and merge revision. Installation remains separate.

## Full verification

Use [Full verification](../.agent-graph/workflows/full-verification.workflow.json) whenever you want to check a committed revision of Agent Graph. It runs independently of **Implement feature**. Delivery needs only its usual quality SDK. Edits, merges, installation and schedules never start full testing.

1. On a [provisioned Linux test Host](offline-tests.md#command-contract-for-integration), register the Agent-Graph checkout and check out the local branch you want to test. Commit any changes you want included. The private Workspace starts at the branch tip. The Workflow definition itself comes from the working directory, so check it for unintended edits.
2. Open **Workflows** → **Refresh** and choose **Run** on **Full verification** under the Project. Keep the default isolated Workspace and select **Start Workflow**. No SHA, issue, PR or provider account is needed.
3. Review any start approval. **Read commit** records the SHA. Check it before approving **Run tests**. This human gate applies to every Attempt, even on a trusted Workflow or a request from a local agent.
4. Open **Run tests** in Live or Replay for progress, durations, counts and [replay commands](feature-tests.md). Only a complete verified pass of all 14 groups succeeds. A verified failure includes a REPAIR line for local reproduction. No agent fixes the code. Missing setup or incomplete results stop the Run. The Workflow does not push, publish, merge or install the app.

Retry uses the original Workspace and Snapshot with new evidence. Start a new Run to test a different commit or updated definition.
