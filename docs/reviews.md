# Multi-Agent Review

Copy [the reusable Workflow](../examples/multi-agent-review.workflow.json) into the registered Project’s `.agent-graph/workflows` directory or the [Global Workflow directory](workflows.md). Call it from a Project Workflow with **Subworkflow**. Load the child to copy its output schema. The parent can also map the inputs directly in JSON.

```json
{
  "file": "multi-agent-review.workflow.json",
  "scope": "project",
  "inputs": {
    "repository": "{{ inputs.repository }}",
    "base": "{{ inputs.base }}",
    "head": "{{ steps.implement.outputs.head }}",
    "strategy": "specialized",
    "reviewers": [
      { "id": "isolation", "area": "Data isolation", "provider": "codex", "model": "gpt-6.3-astra", "effort": "high" },
      { "id": "concurrency", "area": "Concurrency", "provider": "claude", "model": "claude-haiku-5-5", "effort": "low" }
    ]
  }
}
```

Use the Project's canonical checkout path or its granted GitHub `owner/repository`. Set the provider, model and effort for each assignment from the Host’s [Agent Step catalog](agents.md). Each reviewer starts an independent session, even with the same provider. The provider receives the assignment and can inspect the committed diff with read-only Workspace tools. Reviews can use subscription quota.

## Pin and decide

Use full lowercase commit IDs. The base must be an ancestor of the candidate at Workspace HEAD. The service exports the candidate's reachable history into a disposable checkout, verifies the pack and mounts the checkout read-only. Changes to the index or working tree stay out of the diff. The current limits are 64 MiB of packed history and 256 KiB of diff output. An export or inspection failure stops the Step. A change to HEAD during review blocks the decision.

| Strategy | Assignments and rule |
| --- | --- |
| `unanimous` | Two independent reviewers work concurrently. Both must approve. |
| `specialized` | Assign different areas to the two reviewers. Both must approve. |
| `sequential` | The second reviewer receives the first report and must return a critique. Both must approve. |
| `adjudicated` | The third assignment receives both independent reports, examines the same diff and decides with a rationale. |
| `sequentialAdjudicated` | The third assignment decides after the first assessment and the second reviewer's critique. |

Each report must match the assigned reviewer ID, base and head. It must include a rationale and a verdict of `approve` or `requestChanges`. A change request needs at least one finding with a location, severity and evidence. Missing, invalid, stale or failed reports leave the decision pending.

## Recover an incomplete review

The review Step follows its [recovery policy](recovery.md). By default, an invalid report triggers one correction Attempt. The affected reviewer receives validation feedback in a fresh session. A rate limit delays the retry until the provider reset. If sign-in expires, sign in and choose **Resume**.

If the service stops during a session or the retry budget runs out, inspect the failed Run and choose **Retry**. The service checks the candidate again and keeps valid reports only for the same inputs and diff within that invocation. A changed HEAD blocks the old decision. Test the new commit and start a fresh Review Round. Each new Iteration or Run starts new sessions.

## Route the result

For a call named `review`, branch on `steps.review.outputs.approved`. Only the true route may publish. Map `reviewedHead` to the GitHub Step and compare it with the current candidate. GitHub still checks its own required reviews. On false, send `findings` and `rationale` to the repair Step, run the tests and call the Subworkflow again with the new head.

Both routes return `repository`, `base`, `reviewedHead`, `approved`, `verdict`, `rationale`, all individual `reports` in assignment order and the flattened `findings` with `reviewer` attribution. An adjudicated result preserves even the dismissed evidence. Read the adjudicator's rationale alongside it.

Open the calling Step’s **Reviews** tab to see both current actions and the outstanding verdicts. Select a reviewer for the timeline, resolved Prompt, pinned diff and findings. Choose **Both reviews** to compare again. Watch clients can follow `reviewStarted`, `reviewerStarted`, Agent Session events, `reviewerFinished` and `reviewFinished`. Match the Run, Step, Attempt and full call path. A `reviewFinished` event without a `result` leaves the verdict pending. Each reviewer event carries a zero-based `reviewerIndex` into the round's assignments.
