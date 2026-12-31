# Agent instructions

## Graphify

Work from this worktree's root. Before exploring unfamiliar code, run `graphify query "feature or symbol" --budget 600`. Apply this to delegated investigations too. For shared changes, check `graphify callers NAME` or `graphify affected "NAME"`. Verify against source and use direct search if results are incomplete or unavailable.

Run `graphify update .` if the graph is missing or stale and before handing off uncommitted code. Keep graphs local. Once per clone, run `uv tool install graphifyy==0.9.132` and `bash scripts/setup-graphify.sh` to index this checkout and refresh on checkout, commit, merge and rewrite across linked worktrees.

## Deployment monitoring

When you merge a change that should deploy, confirm that every expected deployment starts for the merged commit. Follow each target through all stages, including downstream jobs, rollout, and applicable live checks. If a stage fails, stalls, or never starts, inspect the logs, fix the cause within your authority, and retry safely. Follow any corrective release through the same checks. Report success only after verifying the deployed revision and all required checks for every target. If blocked, report what passed, what remains unverified, and the specific action needed to continue.
