# Issue to PR

[Issue to PR](../examples/issue-to-pr.workflow.json) finishes when GitHub Actions successfully deploys the **merge revision** to the **selected environment**. It never starts a deployment. The repository's push Workflow owns that action.

**[Live Run 1 passed](acceptance.md#live-github-delivery)** with the [single-owner configuration](#single-owner-live-exercise). This exercise makes real writes and uses provider subscriptions. Run it only in an approved disposable repository.

## Verify offline

With the [Linux dependencies](linux.md) installed, run these from the source checkout.

```sh
cargo test --locked --test repair --test github --test triggers
```

The GitHub suite runs the example against a local HTTP simulator and a temporary bare Git repository. Scripted providers use isolated tools to commit the duplicate-export fix. A failed assertion and split verdict force further local work. A CI failure then requires a new commit, passing tests and two fresh assessments before the same PR can advance. The test races approval with a changed head and stale checks, loses write responses, observes unrelated deployments, then retries failed verification without merging again. Other cases cover a rejected gate, an unresolved write, timeout and unknown evidence. The [installed smoke test](linux.md#build) edits the operation on desktop, validates the complete example through MCP and opens a simulated evidence link with a private test launcher.

## Prepare the opt-in test

1. Use a registered, clean checkout whose HEAD is the remote `main` commit. Enable Issues and merge commits. Require a passing `ci` job and a current approving review by a separate collaborator. Use a dedicated environment named `ag-test` with no production resources or secrets. Exclude other deployers from this environment.
2. Configure a PR Workflow that runs the project's build and tests. Configure a separate Actions Workflow on pushes to `main`. For example, this disposable job creates and verifies a local release marker for its exact revision. Keep the environment's deployment records enabled.

   ```yaml
   name: Test deployment
   on:
     push:
       branches: [main]
   permissions:
     contents: read
   jobs:
     deploy:
       runs-on: ubuntu-latest
       environment: ag-test
       steps:
         - run: |
             printf '%s\n' "$GITHUB_SHA" > "$RUNNER_TEMP/release"
             test "$(cat "$RUNNER_TEMP/release")" = "$GITHUB_SHA"
   ```

3. Create an issue with a small reproducible failure, acceptance criteria and an offline regression test. Use [Host access](github.md#host-access) for this checkout only. Grant read access to Deployments, Actions and Checks so the service can verify the deployment and its linked job. Include Maintainer permission and the scoped write permissions. Check [provider readiness](agents.md) and available models. Keep automatic Triggers disabled.
4. Copy these files together into the Project's `.agent-graph/workflows` directory. Replace `EXAMPLE-REVIEWER` with the collaborator's login. Each GitHub operation checks the requested repository against the registered Project grant. Keep commands and environment under operator control.

   | File | Editable behavior |
   | --- | --- |
   | [Issue to PR](../examples/issue-to-pr.workflow.json) | Inputs, readiness, issue lookup, base check, delivery Loop, merge and verification |
   | [Delivery pass](../examples/delivery-pass.workflow.json) | Repair, gated publication, review request and CI inspection |
   | [Published pull](../examples/published-pull.ts) | Isolated selection of the one PR number returned by the open or update route |
   | [Repair Loop](../examples/repair-loop.workflow.json) | Implementation, build, test, review and repair in one inline Loop. Choose Codex, Claude Code or Antigravity CLI on `implement` with a supported model and effort. |
   | [Multi-Agent Review](../examples/multi-agent-review.workflow.json) | Independent read-only sessions. The repair Loop's `review` Step assigns Codex to data isolation and Claude Code to concurrency. |

## Single-owner live exercise

On 17 December 2026 the private [test issue](https://github.com/BrandonTRamos/Agent-Graph-Test/issues/1) led to [PR #2](https://github.com/BrandonTRamos/Agent-Graph-Test/pull/2) and a [successful deployment](https://github.com/BrandonTRamos/Agent-Graph-Test/actions/runs/50054489157) to `ag-test`. See the [Run record](acceptance.md#live-github-delivery) for exact revisions, gate decisions, provider versions and limits. The saved copies differed from the example as follows.

- The owner was the only collaborator and the plan did not support private branch protection. In the delivery pass, remove `request`, route `pull` directly to `inspect`, omit `waitForReview` and use a 240-second inspection timeout. Set deployment verification to 300 seconds. Keep both publication and merge gates. Never remove repository rules to run this variant.
- Keep `gpt-6.3-astra` at high effort. Limit implementation to eight turns and 360 seconds. Constrain the Prompt to inspect the fixture, change only `sum.c`, test, commit and report HEAD. In the repair Loop's `review` Step, use two specialized `claude-fable-5-2` reviewers at high effort. Assign functional correctness to one and C safety, portability and test integrity to the other.
- Ignore `.agent-graph/` and `sum-test`. Use `gcc -std=c11 -Wall -Wextra -Werror sum.c test.c -o sum-test` and `./sum-test` locally and in the read-only PR job on the exact head. Verify that `ci` completed successfully for that head before releasing the merge gate. There were no required GitHub reviews. The two internal reports remained mandatory.

## Run and retain evidence

1. Open **Issue to PR** on desktop or use MCP `loadWorkflow` and `startWorkflow` with the saved revision. Use **Fill from Project** to suggest the registered HEAD, target, new branch and granted repository. Review the values. Supply the repository, target branch, numeric issue, full lowercase base SHA, unused branch such as `agent-graph/issue-482`, trusted offline build and test commands, and `ag-test`. For example, use `make clean all` and `make test` for a compatible fixture. For Rust or npm, first provision the [offline SDK](commands.md#offline-sdk-export) and vendored dependencies. Git must ignore generated files.
2. Review the frozen execution, inputs and isolated Workspace. Inspect each reached child before approving its execution. The readiness Step requires push access and the issue must be open. Compare the tested commit with both reports under **Iterations** and **Reviews**. The repair Loop must return `approved: true` and a full `reviewedHead`. A split decision or failed test returns evidence to the implementer. Each Loop pauses at five unsuccessful passes by default.
3. Review the exact SHA before approving publication. A CI failure feeds filtered checks and job logs to a new repair Loop. Compare the freshly reviewed head at the next publication gate. The update must fast-forward the previous head on the same open PR. Pending GitHub reviews continue polling with capped backoff. Changes requested enter the repair Loop. A stale ref or unavailable checks stop delivery for inspection. Resolve the cause before retrying. A different candidate needs fresh tests and reviews.
4. For the collaborator configuration, have the collaborator review the final commit on GitHub. Compare its required checks, review decision and SHA with the merge gate. On approval the service rechecks the PR and sends that SHA. For an uncertain write inspect GitHub, then **Resume** to reconcile. Never start another Run to repeat a pending write.
5. Follow **verify** in Activity or MCP `watch`. Compare the deployment ID, exact environment and Actions revision with the resulting merge SHA. Use **Open Actions run** to inspect the evidence. If deployment fails, repair it separately and retry verification for the same revision. A retry here only reads GitHub.
6. Retain the Run ID, issue and PR URLs, base, each reviewed and published SHA, check names, conclusions and links, review decisions, gate outcomes, merge SHA, deployment ID, environment, Actions URL and final status. Compare against GitHub before marking the live exercise complete. Exclude raw logs, credentials and signed URLs. Remove the disposable grant afterward.
