# GitHub Steps

Register the checkout in Projects. Create a Project Workflow, add **GitHub** in the editor and select the operation. MCP uses the same Workflow schema, validation, start, watch and intervention operations. Only a human can set grants, trust or approve a gate. Treat issue text, logs and findings as untrusted input.

## Reproduce a GitHub delivery decision

If **Check CI** accepts the wrong revision or stalls, or you change the service’s GitHub inspection or merge logic, run `scripts/check-github` from the checkout root on Linux with Git, Python 3 and Rust (CI uses 1.100.1). No desktop or GitHub grant is needed. Four tests run the service against a loopback simulator with disposable state. For example, a clean PR with a green unrelated job and a skipped **Agent Graph Linux** job must report `failed`, even without branch protection.

The command prints every outcome and saves a private temporary report. For raw diagnostics locally, run `cargo test --locked --test github -- --exact TEST_NAME` with a reported name. Cargo alone can succeed with zero matches. Keep raw logs private. When renaming a case, update the list in the command too.

Agent Graph Linux runs this command on every PR to main and push to main. The Actions summary identifies the tested checkout and, for PRs, its second parent (the proposed head). The delivery Workflow requires that job. GitHub enforcement depends on branch rules. Review verifier changes independently. Full sandbox and desktop coverage requires the [Linux test host](linux.md#build).

## Host access

The service reads a private JSON array from `$XDG_STATE_HOME/agent-graph/github.json` (by default `~/.local/state/agent-graph/github.json`). Create it outside the checkout with mode 0600 in the service's private state directory. Example structure with a placeholder only:

```json
[
  {
    "project": "/absolute/canonical/path/to/checkout",
    "repository": "OWNER/REPOSITORY",
    "maintainer": false,
    "token": "REPLACE-PRIVATELY"
  }
]
```

Use the exact GitHub name and a dedicated fine-grained token limited to that repository. Grant read access for metadata, contents, checks, commit statuses, Actions, deployments, issues and pull requests as needed. For writes enable Maintainer on the Host and grant the corresponding write permissions for contents, issues and pull requests. Use an identity without repository rule bypass. Tokens never belong in Workflow files, command arguments or the service environment. The service supplies credentials only to its built-in HTTPS client. Restricted commands have no access to that client or state directory. Full access exposes Host files and must be authorized separately.

The grant applies to approved Workflows running in that Project. Use Approve on change or Approve every run for untrusted editors. Inspect the resolved inputs as well as the execution diff. A Trusted Workflow can use the granted operations without a new execution review.

## Operations

Every `github` object requires a literal `repository` and `action`. Use whole-value references such as `"{{steps.publish.outputs.pull}}"` for number and text inputs. Keep the reviewer list and polling timeout literal. Declare fields used downstream in the Step's typed outputs and mark guaranteed fields required. The editor supplies common output declarations.

| Action | Profile | Inputs and results |
| --- | --- | --- |
| readiness | Read-only | Checks authenticated repository access. Returns ready, repository, url and canPush. Push permission is a hint, not proof of branch permission. |
| readIssue | Read-only | Takes issue. Returns issue, title, body, state and url. |
| createIssue, updateIssue | Maintainer | Supply title, optional body, and issue for updates. Returns the same fields as readIssue. Creation appends a hidden reconciliation marker. |
| publish | Maintainer | Supply an optional issue, title, optional body, target branch name, exact base, branch under agent-graph/, head and reviewedHead. The two heads must agree. Exports the private Workspace HEAD and no uncommitted files. Pushes a new branch and opens one pull request. To fast-forward a fix, supply the existing pull number and previousHead, its last published commit. Give pull and previousHead together: `0` and `""` open a pull request, which lets one Step in a Loop open the PR in the first pass and update it in later ones. The same rule applies when the file is checked and to the resolved values when the Step runs. Returns pull, url, issue, repository, branch, target, base and head. |
| updatePull | Maintainer | Supply pull, branch, target, base, head, title and optional body. Retains the PR identity. |
| requestReviews | Maintainer | Same PR identity and reviewers as an array of user logins. |
| inspectPull | Read-only | Same PR identity. Returns status, checks, reviews, reviewDecision, requirements, expected and observed revisions and PR link. Set timeoutSeconds (1–3600) to follow pending or unknown results. Otherwise reads once. Name checks in requiredChecks to require each to complete successfully as a GitHub Actions run of this repository on the inspected revision. Until one does, the status stays pending. One that finishes any other way, or only as another source's status, makes it failed. |
| merge | Maintainer | Same PR identity plus reviewedHead. Rechecks GitHub after any approval gate, sends the expected head SHA with the merge, and returns mergeRevision on success. |
| verifyDeployment | Read-only | Require mergeRevision, environment and timeoutSeconds (1–3600). Follow an existing deployment. Return repository, mergeRevision, environment, status, timedOut and url, plus deploymentId, state and conclusion when available. |

Use full lowercase 40-character commit IDs. Pass reviewedHead from the approved Review Round. The broker checks equality and GitHub requirements. The Workflow author controls which review output supplies the value. Internal verdicts never count toward required GitHub approvals. Use the Step's approval field for a human gate.

Inspect **Data** or MCP watch for evidence. An inspection can succeed with status pending, unknown, stale, failed or changesRequested. Route on status, including timedOut when set. A merge requires a clean, mergeable PR with matching base and head, complete passing check evidence, and current required approvals. Missing rollups and truncated lists (over 100 checks or reviews) block merge. Optional failing checks also block. Failed GitHub Actions checks include up to the last 32 KiB of filtered job logs for downloads up to 4 MiB. Other jobs retain their links. Inspect logs before sharing because redaction cannot recognize arbitrary secrets.

Push exports are limited to 64 MiB. Writes are journaled before sending. On restart or retry the service verifies refs, issue markers, PR state, review requests or merge results. Unconfirmed writes pause for human inspection. Resume rechecks the outstanding operation with the original journal. Safe reads use [failure-specific recovery](recovery.md) for temporary network errors, rate limits and sign-in failures. Issue reconciliation checks the 100 newest issues and pull requests. Cancellation cannot roll back remote effects.

## Verify an Actions deployment

Use the [Issue to PR example](issue-to-pr.md) to map the merge result and selected environment. The service filters [deployments](https://docs.github.com/en/rest/deployments/deployments#list-deployments) by SHA and environment, rechecks exact values and uses the first matching deployment on the newest page. Only its latest [status](https://docs.github.com/en/rest/deployments/statuses#list-deployment-statuses) counts. The environment must match. The service extracts an Actions run ID from the repository's GitHub log URL and checks the [run](https://docs.github.com/en/rest/actions/workflow-runs#get-a-workflow-run) by ID, repository and head SHA. It never follows arbitrary status links or issues a deployment request.

The status normally identifies the GitHub Actions bot or app. In the [live exercise](acceptance.md#live-github-delivery), GitHub instead attributed the status to the deployment creator and left its app null. For this case, require the Actions app on the deployment and a matching creator. The service uses the numeric job ID in the log URL to fetch the repository’s check run. The check must identify Actions and match the job ID, full log URL, deployment ID, environment and revision. A successful status also needs a completed successful check. A user-supplied link alone cannot establish success. Include Checks read access in the grant.

Watch for `githubProgress` and `githubFinished`. Pending work or no matching deployment waits until the deadline. Incomplete or inconsistent evidence remains unknown. Only deployment success with a completed successful Actions run succeeds. A failed deployment or failed run stops verification. At the deadline, pending becomes `timedOut` and unknown stays `unknown`, both with `timedOut: true`. Inspect the retained evidence before retrying the read. Network, rate limit and authentication failures use the normal [recovery policy](recovery.md).

## Opt-in live verification

The normal tests use disposable Git repositories and a loopback simulator. They cannot certify GitHub. The following path makes real writes and requires an approved dedicated test repository.

1. Use an existing disposable repository with a main branch, enabled Issues, required CI, a required approving review, a separate reviewer and no production deployment. Configure only its checkout and dedicated Maintainer grant.
2. Start on a local branch with a tested, reviewed commit directly above the remote main commit. Keep this local branch checked out. Record the main SHA, the local HEAD SHA and the reviewed SHA independently.
3. Copy [the delivery Workflow](../examples/github-delivery.workflow.json) to the checkout's .agent-graph/workflows directory. Replace every EXAMPLE/agent-graph-delivery-test and EXAMPLE-REVIEWER. Register the checkout and load the Workflow. Enter an unused agent-graph/ branch name and the three recorded SHAs.
4. Review the frozen execution. Approve the test issue and publication only for this repository. Have the independent reviewer review the published commit on GitHub. Inspect the checks and reviews before deciding the merge gate.
5. Retain only the test repository, Run ID, issue and PR URLs, branch, base, reviewed and observed head, check names and conclusions, review decision and mergeRevision. Compare with GitHub. Exclude credentials, raw responses, logs and signed download links. Remove the temporary grant when finished.

## Verify a push workflow and Amplify together

A repository grant in private `github.json` can opt into one pair of automatic releases. For example, add this property inside the grant.

```json
"release": {
  "region": "us-east-1",
  "appId": "d123example",
  "branch": "main",
  "workflow": "iphone-release.yml"
}
```

Use a dedicated token where possible. To use the Host's existing GitHub CLI login instead, omit `token` and set `"useGhCli": true`. The broker obtains the active github.com token in memory from `/usr/bin/gh` for each operation. This login may have broader rights than a dedicated token. The broker still restricts operations to the granted project and repository. Only enable Maintainer for workflows you intend to publish and merge. The service user's `/usr/local/bin/aws` needs Amplify GetApp, GetBranch, ListJobs and GetJob. No step starts a deployment.

1. Use `prepareRelease` with Maintainer in a private Workspace. It checks push access, squash support, the default branch, the active Actions file, the Amplify repository and auto-build. It returns `base`, `target` and a new `branch` derived from the Run ID. A stale checkout must be clean and fast-forwardable. Only the private copy receives the fetched history, capped at 64 MiB.
2. Use the returned values through review, publication and inspection. Publish accepts a feature without an issue number. For grants with a release configured, merge waits up to one hour for previous releases (five hours for Podcasts), rechecks CI and the reviewed head, and uses squash. Supply the same `requiredChecks` on both `inspectPull` and `merge` to require those checks again immediately before the write. Missing checks, external auto-merge and a stale base block delivery.
3. Use the Read-only `verifyRelease` action with the exact `mergeRevision` and `timeoutSeconds` (1–18000). By default it checks the newest push run for that branch and revision, and the matching Amplify job among the last 50. Every Amplify step must succeed. Inspect `actions`, `amplify`, `jobId` and `url`. The iPhone workflow also distinguishes a confirmed upload from an explicit no-inputs skip. An unconfirmed upload remains labeled as such. A retry checks the same release again.

For `BrandonTRamos/Podcasts` with `iphone-release.yml`, the service also checks that `ci.yml` and `iphone-push.yml` are active and waits for all three workflows before merging. Verification requires the Linux aggregate and the iPhone comparison on the merged revision. A skipped dispatch counts as `skipped` only after a successful comparison while that revision is still the branch tip. This avoids crediting a deferral to a later push. Otherwise verification follows the exact revision's dispatched release. It reports `distributed` only after Xcode Cloud or GitHub confirms upload and the listener access check passes. Missing evidence cannot complete the release. Verification never dispatches a build.

The service binary accepts `--providers`, `--check-workflow /absolute/checkout name.workflow.json` and `--check-release /absolute/checkout owner/repo FULL_SHA` for diagnostics. These commands do not start Runs. To register an existing checkout offline, stop the user service, run `agent-graph-service --register-project /absolute/checkout` and restart the service. Registration grants no trust or approval.
