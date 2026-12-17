# Projects and Git Workspaces

Install Git at `/usr/bin/git`. Open **Projects**, enter the absolute path to the root of a local Git checkout with an initial commit, and choose **Register**. Register more checkouts the same way. Choose a repository and use **Refresh** to see branch changes. Choose **Check providers and GitHub** to check Host sign-in and granted repository access. A missing checkout stays listed with a diagnosis.

**Start project Run** runs the local Wait and Report Steps with one shared Workspace. Ordinary **Start Run** still runs a wait without a repository. The Wait and Report Steps do not edit files or merge commits.

| Mode | Where the Run works | Automatic removal |
| --- | --- | --- |
| Isolated (default) | A new branch and private working tree from the selected local branch tip. | After a successful Run and verified merge, or after the failed or cancelled Run retention period if safe. |
| Existing branch | A private working tree with the same branch name and starting commit. Changes stay in that copy. | Disabled. Manual cleanup affects only the private copy. |
| Current checkout | The registered directory read-only, including local changes. Only one active Run can use this directory. | Never. Manual removal is also unavailable. |

Private copies live under the service state directory in `workspaces/`. Each has a separate Git directory and object database, with no configured remote or shared writable refs. Budget disk space for the selected history. The service copies committed files only. It does not publish commits or grant a writer access to the original repository. Process isolation and validated import of writer commits are separate execution responsibilities.

Select a Run and choose **Inspect** to refresh its branch, commit, file status and cleanup eligibility. **Recover Workspace** protects a finished copy from automatic removal across restarts. Use this before continuing work manually at the displayed path. **Clean up** asks for confirmation and checks Git again. Removal prevents retrying that Run.

The service checks eligible copies at startup and every minute. Failed and cancelled isolated Runs default to seven days of retention from completion. Set the number of days before launch. Zero allows inspection at the next sweep. A successful Run requires a new commit for automatic removal. Manual cleanup can remove an eligible copy earlier.

Cleanup requires the local target branch to contain the Workspace head or a matching GitHub merge verified by the broker. Dirty files (including ignored files), additional refs, unreferenced objects, submodules, unexpected metadata or in-progress Git operations can also block cleanup. Inspect and recover the copy if needed. The service never forces a discard.

## Local service requests

Use the [local socket and event cursor](linux.md#public-local-protocol). Run IDs identify Workspace actions. The optional `workspace` on a Run records ownership, mode, path, branch, target, pinned base, retention, recovery and cleanup state. Recovery and cleanup emit `workspaceRecovered` and `workspaceCleaned` events.

| Request | Reply |
| --- | --- |
| `{"op":"registerProject","path":"/home/user/project"}` | A `project` with a stable ID for the canonical checkout path. |
| `{"op":"projects"}` | All `projects` with current Git details or a per-project error. |
| `{"op":"startProject","project":1,"seconds":30,"mode":"isolated","branch":"main","retentionDays":7}` | A `run`. Mode, branch and retention are optional. Use a local branch name with `existing`, omit it with `current`. |
| `{"op":"inspectWorkspace","id":1}` | Live Git details, `retainUntil` in Unix milliseconds when applicable and a `blocked` reason or null. |
| `{"op":"recoverWorkspace","id":1}` | Updated `run` with automatic removal disabled. |
| `{"op":"cleanWorkspace","id":1}` | Updated `run` if the private copy was safely removed. |

Open a registered Project Workflow to choose the checkout and retention days. These options travel with a queued manual request. Current checkout exposes local changes read-only and cannot be selected by an agent. Use Existing branch for a private writable copy. A verified GitHub merge for the exact reviewed head and target can also establish merge status. See [ADR 0015](adr/0015-run-workspaces.md).
