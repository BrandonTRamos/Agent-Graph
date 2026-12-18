# Recover a Run

Open a Step and select its Attempt. The failure, next action and scheduled retry time belong to that Attempt. A retry creates another Attempt in the same Iteration. The original Run Snapshot, previous outputs, approvals and history survive service restarts. An overdue retry waits while the Run is paused. An explicit Step gate requires approval again before a new Attempt starts.

Use **Resume** after restoring a sign-in. For an unknown write, inspect the remote system and choose **Resume** to check again. For a surviving session, **Resume** tries to reconnect to that session. The local [provider processes](agents.md) cannot survive service termination. For an interrupted Agent Step, inspect the retained Workspace and use Retry for a fresh session. The service never starts a replacement turn on restart. Only a person can resume these decisions. **Cancel** stops scheduling. It cannot undo external work. A cancelled operation with an unresolved effect cannot be retried blindly.

For an interrupted [Multi-Agent Review](reviews.md), choose **Retry** on the failed Run. Each missing report needs a fresh read-only session. Valid reports for the same inputs and pinned diff survive within the invocation. A correction scheduled before a restart still runs when due. Set the recovery policy on the review Step itself, including inside a Loop.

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
- Safe network failures default to three retries with exponential backoff capped at one day. The example waits 2, 4 and 8 seconds. Rate limits default to three retries using the later of the configured delay and the provider reset. GitHub and all three agent providers use a one-minute minimum wait when the service receives a rate-limit error without a usable reset time. An exhausted budget still blocks a manual retry before the reset.
- Invalid structured responses from an external reader or session default to one correction. The next prompt includes validation feedback. A deterministic result mapping requires explicit retry configuration. Invalid values never become downstream outputs.
- When the budget runs out, only the specified fallback can continue. Its target must exist in the same acyclic graph. It cannot rely on missing outputs. Authentication and unresolved effects always pause.
- For [Command Steps](commands.md), use `"recovery":{"testFailure":{"fallback":"repair"}}` to route a nonzero exit and its validated outputs directly to repair. This rule takes precedence over exit-code edges. Without it, existing explicit exit-code routes apply. Timeouts, sandbox failures and interrupted commands stop for inspection. Command text and stderr cannot request automatic retries or impersonate a provider.

## Adapter contract

The service queue commits a pending Attempt before dispatch. The same transaction that records a result or failure saves its events and next deadline. The debug integration tests exercise this contract over a private Unix socket with a disposable simulator. No Workflow field can select that socket. Release builds exclude the simulator.

1. Classify the operation in `run/external.rs` with `External::plan` from a validated Step kind. Use `Read` only for an idempotent lookup, `Write` for a mutation and `Session` for a provider supporting reattachment. Use `LocalSession` for a supervised process that cannot survive, and `Journal` for multi-operation adapters such as GitHub that verify individual intents themselves. The coordinator records the action on the Attempt. Command Steps retain their isolated worker and stop after interruption.
2. Dispatch from `Service::execute_step` in `run/dispatch.rs` after the adapter's own authorization and profile checks. Match `Action::Execute`, `Action::Verify` and `Action::Reattach` explicitly. The latter two must never create new work. Use `run.operation_key()` with the frozen target and scope to correlate the exact Run, call path, Iteration and Attempt. Persist any extra identity before dispatch. The [deployment broker](scripts.md) uses its own random key, target and revision. It marks the Attempt verification-only before sending the payload.
3. Return a filtered `Completion::Output` or a typed `run::external::Failure` through `anyhow`. Use `Network` for transport errors, `Authentication` or `RateLimit { reset_at }` only for definitive refusals, and `InvalidOutput` for a completed but unusable report. Times are absolute Unix milliseconds. Return `Absent` only on authoritative verification. Unavailable verification or reattachment must fail closed. Never return raw credentials or provider errors.
4. The scheduler owns budgets and control flow. Inspect `attempt.recovery` and `retryScheduled`, `interventionRequired`, `routed` and deployment events via Watch. Nested events include `callPath`. A failed Attempt retains its original schedule. The containing invocation's `retryAt` records a currently outstanding deadline.

Isolated Read-only and Developer Command Steps can also configure `timeout`, `execution` and `interrupted` with the same retry count, delay and fallback syntax. A retry may repeat local filesystem effects. Leave retries disabled unless the command tolerates this. Terminated provider sessions require a person to inspect and Retry. The new Attempt starts fresh.

A direct GitHub mutation refusal (401, ordinary 403, 404, 405, 409 or 422) releases only that operation's write intent. A 401 pauses for human sign-in. Rate-limit responses (429 or a rate-limited 403) release only the refused mutation and respect the reset time. Other refusals fail the Attempt for review. A complete receive-pack rejection for the exact destination ref also permits retry. A timeout, ambiguous response, unchanged ref or still-open PR cannot authorize repetition. Replace waits for reconciliation.

The deployment broker uses Verify in release builds. GitHub journal reconciliation operates per mutation. Reattach, sessionReattached, verifyingWrite and writeConfirmed are reserved adapter protocol states for providers supporting surviving sessions or single writes. The socket simulator is test-only. Local provider sessions do not survive Host restart. The SQLite queue retains its historical table name for in-place upgrades. Missing operation metadata on older local Attempts is treated conservatively as interrupted local work.
