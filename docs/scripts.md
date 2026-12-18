# TypeScript and Deployment Steps

Select **TypeScript** in the editor. Under **Source**, keep **In this Workflow** to write the module in the Step's `script`, or choose **TypeScript file** and enter a `.ts` file relative to the Workflow in `scriptFile`. A Step has one or the other; switching removes the other property. Choose **Read-only** and set a timeout. Under **Inputs**, add fields and map literals, Workflow inputs or earlier outputs. Declare the return fields under **Outputs**. Choose **Routes** to connect a validated value to the next Step. Save to preview a file's source. Validation and editing never run the module.

For example, this module doubles a count.

```ts
export default function double({ count }: { count: number }) {
  return { answer: count * 2 }
}
```

The following complete Workflow holds it in `script` and reaches `publish` only for an answer of 42. To keep the module in `double.ts` next to the Workflow instead, replace `script` with `"scriptFile": "double.ts"`.

```json
{
  "name": "Double",
  "version": 1,
  "inputs": {
    "type": "object",
    "properties": { "count": { "type": "integer" } },
    "required": ["count"]
  },
  "steps": [
    {
      "id": "calculate",
      "profile": "readOnly",
      "script": "export default function double({ count }: { count: number }) {\n  return { answer: count * 2 }\n}\n",
      "typescript": {
        "inputSchema": {
          "type": "object",
          "properties": { "count": { "type": "integer" } },
          "required": ["count"]
        },
        "inputs": { "count": "{{ inputs.count }}" },
        "timeoutSeconds": 10
      },
      "outputs": {
        "type": "object",
        "properties": { "answer": { "type": "integer" } },
        "required": ["answer"]
      },
      "next": [{ "to": "publish", "when": { "ref": "steps.calculate.outputs.answer", "equals": 42 } }]
    },
    { "id": "publish", "result": {}, "outputs": { "type": "object", "properties": {} } }
  ]
}
```

Use a single module with erasable TypeScript syntax, Node built-ins and a default function. Async functions work. The runtime strips types. JSON Schema validates mapped inputs and returned data. Reserve stdout for the automatic JSON result. Script diagnostics, malformed data and remote messages are withheld. Activity shows failures, timeout and route decisions. Inspect **Data** for resolved inputs and results and **Details** for the captured script, mapping and restrictions. Treat all Workflow files and data as public to authorized readers. Never include credentials.

The Host runs the frozen source in bubblewrap with private namespaces, an empty inherited environment, read-only inputs, no checkout, no Host home and no network. The seccomp policy permits runtime threads and denies subprocess creation. The [Linux installer](linux.md) stages Node 22.24.0 as `agent-graph-node` beside the service. For development, the Host can set `AGENT_GRAPH_NODE` to that trusted executable's absolute path. A missing or incompatible runtime fails the Attempt. The service uses the [Command limits](commands.md#host-support) and checks for cancellation. A retry uses the original Run Snapshot. Editing a script, inline or in its file, changes the next Run's execution revision.

## Deploy through a Host adapter

Choose **Deployment** on a TypeScript Step. Enter a target identifier and map the string input `revision` to the exact revision to deploy. Use 1–128 letters or digits, dots, underscores or hyphens. The Step has `"profile": "deployment"` and a `target` inside `typescript`. Every Attempt requires a human decision showing the target and resolved revision, including on Trusted Workflows. The script has the same isolation as Read-only. Its validated return object becomes the deployment payload. Only a verified success releases the result to graph conditions.

The Host owner must provide a trusted local adapter for the destination. No cloud adapter or credentials are installed by default. For target `stage`, use the following files in the service's private `$XDG_STATE_HOME/agent-graph/deployments` directory (default `~/.local/state/agent-graph/deployments`).

- `stage.json` is an owner-only file (mode 0600) binding one Workflow and Step to a dedicated adapter credential. For a Project Workflow, include the canonical absolute project path as `source.project`. Keep the file outside repositories and Workflow directories.
- `stage.sock` is a Unix stream socket served by the same user. The broker pins this socket and checks the peer before transmitting the credential. Symlinks are rejected.

Example grant for a Global Workflow with a synthetic credential only:

```json
{"source":{"file":"release.workflow.json"},"stepId":"deploy","credential":"synthetic-example"}
```

Each connection exchanges one newline-terminated JSON request and response. The adapter must authenticate, enforce the target and revision independently of payload data, deduplicate by operation key, and support read-only status queries. It must never execute payload text as a command. Return a response within 8192 bytes including its newline. The script timeout also bounds each adapter request, capped at 30 seconds per request.

```json
{"action":"deploy","operation":{"key":"aabbccddeeff00112233445566778899","target":"stage","revision":"abcd1234"},"payload":{"artifact":"app"},"credential":"synthetic-example"}
```

```json
{"operation":{"key":"aabbccddeeff00112233445566778899","target":"stage","revision":"abcd1234"},"status":"succeeded"}
```

The service commits the operation identity and payload against the Attempt **before** dispatch. A missing, mismatched or uncertain response triggers a lookup using the same request with `"action":"status"` and no payload. After a service interruption, a recorded request can only trigger a lookup. A matching `succeeded` or definitive `failed` response finishes the Attempt. A status query may also return `absent` when the target can prove that it never accepted the request and cannot apply it later. A temporarily missing record is insufficient. Confirmed absence uses [network recovery](recovery.md) and requires a fresh deployment approval before another send. Return `unknown` for any uncertainty. An unresolved outcome pauses the Run. **Resume** checks status again. Cancelling leaves the operation identity in remaining effects and blocks retry. Inspect the target before considering another Run. A confirmed failure allows retry through a fresh gate.
