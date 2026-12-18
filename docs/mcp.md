# Connect a local MCP client

The [Linux installer](linux.md) includes `~/.local/bin/agent-graph-mcp`. The adapter uses standard input and output. It connects to the same private Unix socket as the desktop. It opens no network listener. Closing the client leaves the service and its Runs running.

## Start a Workflow without a credential

Run the adapter under the same Linux account as the service. Give it the same `HOME` and `XDG_STATE_HOME`, leave `AGENT_GRAPH_TOKEN` unset and adjust the executable path for your account.

```json
{
  "mcpServers": {
    "agent-graph-review": {
      "command": "/home/alex/.local/bin/agent-graph-mcp",
      "args": []
    }
  }
}
```

Call `capabilities` with `{}` to confirm `localStart: true`. Call `startWorkflow` with the filename, typed inputs and, for a Project Workflow, the absolute repository directory.

```json
{"source":{"project":"/home/alex/repo","file":"review.workflow.json"},"inputs":{"issue":14,"approved":false}}
```

Omit `project` for a Global Workflow. A named agent Trigger can receive event data in `inputs`. Agent starts use the default isolated Workspace for registered Projects. They skip start review even after edits. Explicit Step gates, Full access and integration permissions still apply. A start returns the new Run or a request status. The [overlap policy](triggers.md) applies, so a Workflow configured to replace matching Runs can cancel earlier work. Monitoring history, editing and controlling Runs require separate grants.

## Optional scoped access

Set a credential to use a single Workflow grant. The service enforces its scope and access level on every operation. An malformed or revoked credential fails. Unset the variable to use local start access again.

1. In **Workflows**, choose **Access** on the Workflow card. For an unlisted file or to grant creation at a new filename, choose **New Workflow**. Enter the scope, filename and, for Project, the absolute repository directory. Choose **Load Workflow** for an existing file or **Manage access** for a new one.
2. Expand **Trust and grants** if it is closed. Enter an agent name, select Run access and independently choose **Allow Workflow authoring**. For an author-only agent, set Run access to **None**. Choose **Grant access** and copy the one-time credential into a secret store.
3. Add a local stdio server to your MCP client. Set the command to the absolute path of `agent-graph-mcp` with no arguments. Inject the credential into the child process as `AGENT_GRAPH_TOKEN` using the client's secret manager. Give it the same `HOME` and, if customized, `XDG_STATE_HOME` as the service. Keep the credential out of prompts, files, logs and command arguments. The adapter rejects its own credential and common credential patterns in requests and replies. This check cannot identify arbitrary secrets, so use only non-sensitive Workflow data. Configure a separate instance for each grant.
4. Connect and request `tools/list` to discover the available tool names and JSON input schemas. Call `capabilities` with `{}` for the canonical `source`, independent `author` flag, Run `level` and supported `operations`. Pass the returned source unchanged wherever required. Unsupported Agent Session controls are absent. Reconnect after upgrading the binaries.

The service rechecks access on every operation. **Revoke**, reusing the agent name, and **Reimport Workflow** invalidate existing credentials immediately. Creating a file with `saveWorkflow` also resets prior grants and trust. Load it in the desktop and issue a new grant to allow continued editing. Review the [local security boundary](linux.md#public-local-protocol) before giving an agent access to your account.

## Use the tools

Tool results include JSON in both structured content and text. On a tool failure, check `isError` and the `error` message. If the service disconnects during a write, reload or inspect history before retrying.

| Grant | Available tools |
| --- | --- |
| No credential | `startWorkflow`, `capabilities`, `providers` and `workflowSchema`. |
| Any valid grant | `capabilities`, `providers` and `workflowSchema`, all with empty arguments. |
| Authoring | `loadWorkflow`, `validateWorkflow`, `saveWorkflow`, `prompt`. |
| Observe | `watch` for current Runs and cursor-based activity. |
| Operate | Observe plus `startWorkflow`, `pause`, `resume`, `cancel`, `retry`. |
| Override | Operate plus `sessionAction` and `overrideStep` within the bounds below. |

To edit, call `loadWorkflow` with `{"source":{"file":"review.workflow.json"}}` for the Global [example](../examples/review.workflow.json). Preserve the complete `definition`, including layout, referenced Prompt filenames and conditions. Referenced file contents appear in `files`. Use `prompt` with `source` and a relative Markdown `file` to read a referenced Prompt. Supply `text` to create, or `text` and the Prompt revision to replace. Editing a Prompt shared across grants requires the owner in the desktop. Send the draft and source to `validateWorkflow`, then include the loaded `revision` with those fields in `saveWorkflow`. Omit the revision only to create. Reload and reconcile on conflict.

To start that example, call `startWorkflow` with `{"source":{"file":"review.workflow.json"},"inputs":{"issue":14,"approved":false}}`. Optionally supply the loaded revision. With Operate or Override, use the returned `run.id` for controls such as `pause` with `{"id":1}`. A paused Run with `authorization.pending` needs a person in the desktop. No agent can approve, authorize Full access, change trust or manage grants.

Call `watch` with `{"after":0}`. Each call returns one frame. Replace the Run list and append its ordered events before polling with the returned `cursor`. The cursor spans all activity, so gaps are normal. Inspect `steps[].attempts` for outputs and errors, `authorization.pending` for decisions, and `events` for routing and Interventions. Use Run ID, Step ID and Attempt number to refer to the same work across clients.

To intervene, pause while a wait Attempt is still active. Supply a reason and at least one change to `overrideStep`. For example, `{"id":1,"stepId":"review","attempt":1,"reason":"Recheck the evidence","instructions":"Check the failing assertion","outputs":{"ok":false},"branch":"fix"}`. Instructions append to the Attempt prompt. Replacement outputs must match the frozen schema. Branches must target a declared outgoing Step without an existence guard. The service records the actor and reason and leaves the snapshot unchanged. Refresh before resuming because active waits can finish while paused.

On services supporting Loops, Override also offers `extendLoop`. At a Loop limit pause, send the Run `id`, the current `loopPause.id` as `decision`, a positive integer `additional` and a nonempty `reason`. The decision is single-use. A new Run still uses the saved limit.

## Agent Sessions

Use `providers` to discover available models, efforts, profiles and capabilities. For [Agent Steps](agents.md), `watch` exposes `attempt.session` and activity events. Use the current `session.turn` and an advertised action, for example `sessionAction` with `{"id":1,"turn":"<turn>","action":"reply","text":"Check the export module."}`. Reply and redirect require text. Allow, deny and interrupt take no text. Refresh after submitting. The service records the actor and rejects stale and unsupported requests. An Override grant can consent to a command within the approved profile. Human Approval Gates remain desktop-only.

An Override may adjust a paused active data, Agent or Command Step when the Step is unprotected. Local data routes may end together or reconverge on the same mandatory operation, including through recovery paths. Before that operation, edited or skipped data cannot feed its inputs, its routing, later Steps or a child return. To target a sequential nested Step, supply its leaf stepId and Attempt number and copy the complete callPath from its stepStarted event. Parallel calls and ambiguous Loop history references are excluded. A reviewed head, test result or approval used by delivery cannot be substituted. Executable Attempts retain the original validated result. Adjustments affect downstream data only, cannot turn an execution failure into success, and suppress Workflow completion Triggers. Use session actions for live instructions.

Observe also exposes `projects` (only the registered Project for this grant, empty for Global) and `inspectWorkspace` (only Runs in the granted import generation). Recovery and removal remain desktop-only.

The adapter can be upgraded separately from the running service. It advertises Loop extension only after the service reports support, including during a staggered upgrade.
