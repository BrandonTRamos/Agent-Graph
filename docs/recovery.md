# Recover a Run

Open a Step and select its Attempt. The failure, next action and scheduled retry time belong to that Attempt. A retry creates another Attempt in the same Iteration. The original Run Snapshot, previous outputs, approvals and history survive service restarts. An overdue retry waits while the Run is paused. An explicit Step gate requires approval again before a new Attempt starts.

Use **Resume** after restoring a sign-in. For an unknown write, inspect the remote system and choose **Resume** to check again. For a disconnected session, **Resume** tries to reconnect to that session. Only a person can resume these decisions. **Cancel** stops scheduling. It cannot undo external work. A cancelled operation with an unresolved effect cannot be retried blindly.

## Configure a Step

Set `recovery` on a Workflow Step in JSON or through the MCP definition operations. Use the categories relevant to that Step. For example, an adapter that returns structured reviews can use the following policy.

```json
{
  "recovery": {
    "network": { "maxRetries": 3, "delaySeconds": 2, "fallback": "offline" },
    "rateLimit": { "maxRetries": 2, "delaySeconds": 60 },
    "invalidOutput": { "maxRetries": 1, "fallback": "manualReview" }
  }
}
```

- Each limit counts additional Attempts of that category in the current invocation. Set it to zero for immediate fallback or failure. The supported range is 0–100. Delays are 1–86400 seconds and default to one second.
- Safe network failures default to three retries with exponential backoff capped at one day. The example waits 2, 4 and 8 seconds. Rate limits default to three retries using the later of the configured delay and the provider reset.
- Invalid structured responses from an external reader or session default to one correction. The next prompt includes validation feedback. A deterministic result mapping requires explicit retry configuration. Invalid values never become downstream outputs.
- When the budget runs out, only the specified fallback can continue. Its target must exist in the same acyclic graph. It cannot rely on missing outputs. Authentication and unresolved effects always pause.
- For [Command Steps](commands.md), use `"recovery":{"testFailure":{"fallback":"repair"}}` to route a nonzero exit and its validated outputs directly to repair. This rule takes precedence over exit-code edges. Without it, existing explicit exit-code routes apply. Timeouts, sandbox failures and interrupted commands stop for inspection. Command text and stderr cannot request automatic retries or impersonate a provider.

## Adapter contract

The service queue commits a pending Attempt before dispatch. The same transaction that records a result or failure saves its events and next deadline. The debug integration tests exercise this contract over a private Unix socket with a disposable simulator. No Workflow field can select that socket. Release builds exclude the simulator.

