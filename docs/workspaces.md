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

## What cleanup verifies

The local target branch must contain the Workspace head, or the GitHub broker must have verified a merge for that exact reviewed head and target. Each Parallel writer and integration copy must have its commits in the parent branch. The service can retire those copies while the parent awaits its own merge. Recovery on the parent protects the group from automatic cleanup.

**Inspect** reports whether manual cleanup is safe now. A null `blocked` means the copy passed inspection. Automatic cleanup also applies the mode, recovery, retention and new-commit rules above. Active workers, uncommitted edits, untracked files, hidden index entries, submodules, unexpected refs, Git operations in progress and unreachable objects can all prevent removal. The service reduces Git status, index and object checks to short results inside the inspection environment. A large dependency tree does not need to fit in the command output limit. Errors during inspection prevent removal.

### Ignored files and offline builds

Ignored files block cleanup by default. Only successful, unrecovered isolated copies with sandboxed Git inspection can qualify for the following exceptions. Inspection uses an isolated, read-only Python 3 verifier with the [offline Developer SDK](commands.md). It never runs the project's install or build scripts.

- For `node_modules/` or `desktop/node_modules/`, the npm installation lock must match entries in the tracked lockfile. Installed files must match the SHA-512 verified package archives in the Host SDK's `agent-graph-npm` export. The verifier checks executable links and the esbuild platform binary as well.
- For `target/npm-cache/`, cached files must match the SDK export. npm debug logs must match the offline install arguments and timestamps of recorded builds or matching agent tool calls. The empty update marker also needs a matching execution interval.
- For `desktop/dist/`, the file list and sizes must agree with the Vite report of the recognized offline build for that head. File change times must fall within that build. A parent build cannot authorize these outputs in a Parallel copy.

`generated` is true when the ignored files passed verification. Unknown layouts, added files, changes to package contents, unrelated ignored files such as `.env`, missing evidence or an unavailable SDK keep the copy. This includes files elsewhere in `target/`. Failed and cancelled Runs retain the strict ignored-file check even after their retention period expires. **Recover Workspace** before manually editing or saving anything you need. Manual cleanup applies the same file and merge checks.

### Recovery and disk usage

The service rechecks ownership, Run state and Git before removal. It records a pending rename in SQLite and moves each candidate to a unique private name for the final inspection. The cleanup event and removal decision commit together. A sweep restores an uncommitted rename without overwriting a replacement. After commit it can finish an interrupted deletion using the recorded device and inode, even when part of `.git` is already gone. Repeating **Clean up** on a cleaned Run returns the existing Run.

After successful cleanup, the service also removes that Run's private provider transcripts unless the Workspace was recovered. New conversations have a recorded owner and directory identity. On upgrade, the service only adopts unambiguous conversation keys recorded in `sessionStarted` events and skips replaced or newer directories. It never sweeps unknown directories by age or filename. Retained, failed, cancelled and recovered Runs keep their transcripts. Ordinary command scratch space is temporary, and disposable review and validation copies are released when their guards close.

SQLite keeps the Run snapshot, Attempts, execution logs, review reports, session identifiers, events and GitHub references for inspection and replay. The registered checkout and shared read-only SDK remain in place. To measure reclamation, compare the Run's Workspace and its recorded session directories before and after the normal sweep or **Clean up**. The history database will still occupy space.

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
