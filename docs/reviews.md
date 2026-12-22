# Multi-Agent Review

Add a **Review** Step to the Workflow that produces the change. [The example](../examples/multi-agent-review.workflow.json) is a complete Workflow with one Review Step. Write the reviewers as a literal list in the Step.

```json
{
  "id": "review",
  "profile": "readOnly",
  "review": {
    "repository": "{{ inputs.repository }}",
    "base": "{{ inputs.base }}",
    "head": "{{ steps.implement.outputs.head }}",
    "strategy": "specialized",
    "reviewers": [
      { "id": "isolation", "area": "Data isolation", "provider": "codex", "model": "gpt-6.3-astra", "effort": "high" },
      { "id": "concurrency", "area": "Concurrency in {{ inputs.feature }}", "provider": "claude", "model": "claude-haiku-5-5", "effort": "low" }
    ]
  }
}
```

A reviewer's `area` may embed references such as `{{ inputs.feature }}`. Validation checks them like Prompt references.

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

For a Step named `review`, branch on `steps.review.outputs.approved`. Only the true route may publish. Map `reviewedHead` to the GitHub Step and compare it with the current candidate. GitHub still checks its own required reviews. On false, route back to the enclosing Loop. The next pass reads `loop.previous.review.outputs.findings` and `rationale`, repairs, runs the tests and reviews the new head.

Both routes return `repository`, `base`, `reviewedHead`, `approved`, `verdict`, `rationale`, all individual `reports` in assignment order and the flattened `findings` with `reviewer` attribution. An adjudicated result preserves even the dismissed evidence. Read the adjudicator's rationale alongside it.

Open the Review Step’s **Reviews** tab to see both current actions and the outstanding verdicts. Select a reviewer to replace the Step’s tabs with its own. **Activity** tells its timeline in words, with each event’s Raw JSON on demand. **Findings** shows the verdict, rationale and findings, or says that the verdict is pending or the report failed. **Changes** holds the pinned diff. **Details** holds the resolved prompt, Agent Session, revision, Host and profile. Choose **Both reviews** to compare again. Watch clients can follow `reviewStarted`, `reviewerStarted`, Agent Session events, `reviewerFinished` and `reviewFinished`. Match the Run, Step, Attempt and full call path. A `reviewFinished` event without a `result` leaves the verdict pending. Each reviewer event carries a zero-based `reviewerIndex` into the round's assignments.

## Repair until approved

Copy [Repair until approved](../examples/repair-loop.workflow.json) into the registered Project’s `.agent-graph/workflows` directory. It is one file: the repair Loop holds its implement, build, test and review Steps inline, and `review` is a Multi-Agent Review Step of its own. Open it directly, or copy its Steps into a larger Workflow.

Supply five required strings.

| Input | Value |
| --- | --- |
| `repository` | Canonical Project path or granted GitHub `owner/repository` |
| `base` | Full lowercase commit ID for the base of every diff |
| `issue` | Issue description and acceptance criteria for the offline implementer |
| `buildCommand` | Shell program to rebuild from the current commit, such as `make clean all` |
| `testCommand` | Shell program to run the regression suite, such as `make test` |

[Issue to PR](issue-to-pr.md) holds its own copy of these Steps and adds the issue text and failed CI checks to the implementer's Prompt as untrusted evidence.

Choose trusted build and test commands. Both run as shell code under the offline Developer profile. Keep generated files ignored and rebuild them each pass. A changed HEAD or dirty Git status blocks the candidate. Check available models and efforts on this Host before starting. The implementation Step defaults to Codex. Edit it to use Claude Code or Antigravity CLI if desired. Reviews assign data isolation to Codex and concurrency to Claude Code.

Each pass starts with `implement`. Its Prompt includes the previous build and test commands, exit codes and both filtered streams, plus any attributed findings and rationale. A failed build skips tests and review. A failed test skips review. A valid split verdict sends both reports into history and the findings into the next Prompt. An invalid report stays in the same Iteration for recovery. The next candidate must be a new commit and must pass a fresh build, test and unanimous Review Round.

Open **Iterations** to select a pass, inspect an Attempt and check its route and remaining budget. **Reviews** shows each pinned diff and report. A failed build or test, or a review that requests changes, routes back to the Loop for another pass. An approving review routes to `accepted`, which records the approved commit and ends the pass without routing back. The Loop exits and `ready` checks `steps.accepted.outputs.reviewedHead`. A requested sixth pass pauses for an extension by default.

To deliver, add Steps after `ready` in the same file. Use `{{ steps.accepted.outputs.reviewedHead }}` as the approved revision and preserve the GitHub Step’s current-head check. Only an approving pass reaches `accepted`, so the Workflow result returns `approved: false` and an empty `reviewedHead` when no commit was approved. A configured `onLimit` fallback therefore hands off no commit, even when the final pass reached a review that requested changes. The example stops before any remote action.

Run `cargo test --locked --test repair` for the offline duplicate-export scenario. A C test synchronizes two requests at the initial lookup and reproduces the inspector’s assertion. Scripted Codex and Claude Code processes use the real isolated tools. A local delivery marker stands in for publication.
