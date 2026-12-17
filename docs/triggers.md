# Start Workflows from events

In the desktop editor, select **Workflow**, declare the input types, and choose **Add Trigger** for each rule. Save, then open **Trust and grants** on the saved Workflow. Create or select an Operate grant, review the rules and choose **Enable Triggers**. You can discard the displayed credential if no MCP client needs it. Only a person can bind automatic rules to a grant. The service stores the binding outside the Workflow. Reimport clears it.

Authoring alone cannot activate automation. Each automatic request checks the original grant, current rules, mapped input types and current trust. Approval and Step gates still apply. Changing rules or overlap settings requires enabling them again. Replacing or revoking a grant invalidates the binding. Enabling again resets schedules, GitHub baselines and delivery IDs. Disable before removing a rule. Existing Runs continue independently.

## Definition

Add these fields to a Workflow with a string `repo` and integer `issue` input.

```json
{
  "overlap": { "policy": "queue", "groupBy": ["repo", "issue"] },
  "triggers": [
    {
      "id": "opened",
      "kind": "github",
      "repository": "example/project",
      "filter": { "type": "IssuesEvent", "payload.action": "opened" },
      "inputs": { "repo": "{{event.repo.name}}", "issue": "{{event.payload.issue.number}}" }
    },
    {
      "id": "hourly",
      "kind": "schedule",
      "everySeconds": 3600,
      "inputs": { "repo": "example/project", "issue": 42 }
    },
    {
      "id": "afterReview",
      "kind": "workflow",
      "file": "review.workflow.json",
      "filter": { "status": "succeeded" },
      "inputs": { "repo": "example/project", "issue": "{{event.inputs.issue}}" }
    },
    {
      "id": "ticket",
      "kind": "webhook",
      "filter": { "action": "open" },
      "inputs": { "repo": "{{event.repo}}", "issue": "{{event.issue}}" }
    }
  ]
}
```

Filters compare all dotted fields for exact JSON equality. An empty filter matches every event. Array positions start at zero. Each input accepts a JSON literal or a whole-field reference with an optional fallback such as `{{event.number ?? 42}}`. Treat mapped text as untrusted. Inputs persist in Run Snapshots and may be visible to observers. Keep secrets out of event data.

| Source | Event and behavior |
| --- | --- |
| manual | Select a named manual Trigger and enter a JSON event in the desktop launch form. Direct typed inputs remain available. |
| agent | MCP startWorkflow accepts an optional trigger ID and uses inputs as that Trigger's event. An agent can select only an agent Trigger. Omit trigger for direct typed inputs. |
| schedule | Set everySeconds from 1 to 31536000. The first deadline follows activation by one interval. After downtime only the latest missed deadline fires. The event contains kind and dueAt in Unix milliseconds. |
| workflow | Match a file in the same Project or Global scope. Events contain kind, file, runId, status (succeeded or failed), inputs and outputs. Cycles are rejected. Enabling a mapping can share the selected data with observers of the destination Workflow. |
| github | Register the checkout and configure [private GitHub access](github.md). The service reads the 100 most recent repository events every minute. The first successful page establishes a baseline. Later pages deliver unseen IDs oldest first. Use the event's type and payload fields. For Actions CI set the type filter to WorkflowRunEvent and read payload.workflow_run. Each change of attempt, status or conclusion is distinct. Polling may miss short transitions or events beyond the page. |
| webhook | The JSON body is the event. Follow the separate Host setup below. |

## Overlap and inspection

The default is parallel. Grouping uses the declared input names after mapping. An empty list groups all requests for the Workflow. A paused Run counts as active. Queue waits in arrival order, skip records a reason, and replace cancels matching Runs and waits for outstanding workers to stop. Newer replacements supersede waiting replacements. Cancellation cannot undo external effects. Replacement stays queued while a write, deployment or remote session is unresolved. Inspect the original Run and use [recovery](recovery.md) to verify its outcome. The latest authorized replacement can then proceed. Cancelling the original Run while its operation is unresolved fails the waiting replacement. Cancellation is not proof of absence.

Open **Trigger activity** on the loaded Workflow for recent requests and Run links. MCP watch returns scoped events with a request object containing sourceKind, Trigger ID when applicable, status and reason. Use the request ID to follow a queued request through to its Run ID. A start can return a request instead of a Run. Interactive queued requests require the same saved revision. Automatic requests use the current Workflow at admission and fail if the authorized rules have changed.

## Optional webhook receiver

No HTTP receiver starts by default. For a dedicated loopback receiver, create a private file at `$XDG_STATE_HOME/agent-graph/webhooks.json` (default `~/.local/state/agent-graph/webhooks.json`) with mode 0600 and restart the service. Each route binds a unique random bearer secret of at least 32 characters to one Workflow and Trigger. Generate the secret privately. The sample uses a placeholder.

```json
{
  "listen": "127.0.0.1:8462",
  "routes": [
    {
      "source": { "project": "/absolute/canonical/project", "file": "triage.workflow.json" },
      "trigger": "ticket",
      "secret": "REPLACE-PRIVATELY"
    }
  ]
}
```

Omit project for a Global Workflow. Send POST /events with Content-Type application/json, Authorization Bearer followed by the secret and an X-Delivery-Id unique to the event. Send a JSON object up to 64 KiB. For example, the ticket rule above matches `{"action":"open","repo":"example/project","issue":42}`. A 202 means the service recorded the request. A 204 means a duplicate or filter mismatch. Invalid payloads or missing authentication return a 4xx response. For external senders, terminate TLS at a trusted reverse proxy forwarding only this path. Keep control.sock private. Never use a Workflow grant as the webhook secret.
