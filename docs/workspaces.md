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

The service checks eligible copies at startup and every minute. After a file, object or artifact check blocks cleanup, automatic retries for that Run start at two minutes and double up to one hour. Restarting the service resets this delay. Manual inspection and cleanup bypass this delay. Requests for the same Run wait for any inspection or cleanup already in progress. An unmerged branch continues to get the usual merge checks. Failed and cancelled isolated Runs default to seven days of retention from completion. Set the number of days before launch. Zero allows inspection at the next sweep. A successful Run requires a new commit for automatic removal. Manual cleanup can remove an eligible copy earlier.

## What cleanup verifies

The local target branch must contain the Workspace head, or the GitHub broker must have verified a merge for that exact reviewed head and target. Each Parallel writer and integration copy must have its commits in the parent branch. The service can retire those copies while the parent awaits its own merge. Recovery on the parent protects the group from automatic cleanup.

**Inspect** reports whether manual cleanup is safe now. A null `blocked` means the copy passed inspection. Automatic cleanup also applies the mode, recovery, retention and new-commit rules above. Active workers, uncommitted edits, untracked files, hidden index entries, submodules, unexpected refs, Git operations in progress and unreachable objects can all prevent removal. The service reduces Git status, index and object checks to short results inside the inspection environment. A large dependency tree does not need to fit in the command output limit. Errors during inspection prevent removal. If the Git check times out or returns an unknown result, **Inspect** shows the file status as unknown. The reply sets `dirty` to true and includes `inspectionError` even if another issue already blocks cleanup.

### Ignored files and offline builds

Ignored files block cleanup by default. Only successful, unrecovered isolated copies with sandboxed Git inspection can qualify for exceptions. The service checks merge eligibility before verifying artifacts. Automatic sweeps skip expensive file and object checks when the branch is unmerged. **Inspect** still reports file status in that case. `generated` is true only when the verifier ran and accepted all ignored files.

A [Developer Command](commands.md) can declare `disposableOutputs`. The Host checks each directory before execution. A missing directory or one that matches the previous fingerprint is safe to refresh. When the Command exits normally, including a nonzero exit followed by a repair, a separate read-only Python verifier records a SHA-256 digest per directory. Each digest covers names, metadata, change times, file contents and link targets. Only ignored files qualify. Links must resolve inside the same output directory. Tracked files, special files and nested Git directories prevent enrollment. A new Parallel copy starts without its parent's fingerprints.

If an Agent or another Step changes a directory between builds, the next declaring Command must replace its files. The verifier checks that every file and link has both a creation time and a change time within that execution. Touching an old file cannot establish that it came from the build. Where creation times are unavailable or older files survive, the service requires the independent offline checks below for that directory. This allows earlier verified npm logs to survive a later install. If neither check succeeds, the copy stays available for inspection.

Cleanup compares all current fingerprints with the recorded values before applying any offline checks. A changed digest, an additional ignored file outside those directories or a verification error keeps the copy. The service never uses a previous inspection result to authorize deletion. The delivery Workflow declares `desktop/node_modules` and `target/quality` for offline checks and `desktop/dist` for the bundle.

Each delivery quality check copies the offline npm export into `/tmp/npm-cache` inside its own sandbox. The implementation Agent gets the same instructions for any offline install. The cache and logs disappear with that Command or tool call, even on failure. They share the 64 MiB temporary filesystem with other scratch files. Keep the SDK export small enough to leave room for npm and the build. The Workflow does not clear or declare a pre-existing `target/npm-cache`. Files there block cleanup of a new delivery with a recorded manifest.

For directories requiring independent checks and for older copies without recorded fingerprints, an isolated verifier can recognize offline builds using the [offline Developer SDK](commands.md). It never runs the project's install or build scripts. If the export changed or is unavailable, inspect the retained files and check the original SDK before retrying cleanup.

- For `node_modules/` or `desktop/node_modules/`, the npm installation lock must match entries in the tracked lockfile. Installed files must match the SHA-512 verified package archives in the Host SDK's `agent-graph-npm` export. The verifier checks executable links and the esbuild platform binary as well.
- For `target/npm-cache/`, cached files must match the SDK export. Only the legacy delivery build supplies execution intervals for persistent npm logs. Each log must contain numbered npm records, one installation title and one argument record matching the offline install. The filename timestamp and file change time must match the recorded build or a matching Agent tool call. For a legacy log with `--ignore-scripts`, the service requires the recorded tool command `npm --prefix desktop ci --offline --ignore-scripts --cache="$PWD/target/npm-cache" --no-fund --no-audit` and its matching result in the same Attempt. Variations keep the copy. The empty update marker also needs a matching execution interval.
- For `desktop/dist/`, the file list and sizes must agree with the Vite report of the recognized offline build for that head. The verifier accepts grouped sizes such as `1,234.56 kB` for `index.html` and recognized hashed scripts, styles, images and fonts. File change times must fall within that build. A parent build cannot authorize these outputs in a Parallel copy.

For these older builds, unknown layouts, modified packages, unrelated ignored files such as `.env` and other files under `target/` keep the copy. Failed and cancelled Runs retain the strict ignored-file check even after their retention period expires. **Recover Workspace** before manually editing or saving anything you need. For a failed or cancelled Run, copy valuable work outside the Workspace, remove only files you have confirmed are disposable, then inspect again. Manual cleanup applies the same file and merge checks.

### Recovery and disk usage

The service rechecks ownership, Run state and Git before removal. It records a pending rename in SQLite and moves each candidate to a unique private name for the final inspection. The cleanup event and removal decision commit together. On failure the service restores uncommitted renames before releasing the Run lock. At startup it reconciles pending renames before scheduling work or accepting requests. Restoration never overwrites a replacement. After commit it can finish an interrupted deletion using the recorded device and inode, even when part of `.git` is already gone. Git verification and recursive deletion run outside the scheduler lock. A manual `cleanWorkspace` request retries committed deletions immediately, including Parallel copies while the parent is still awaiting merge. The parent must pass its own checks before removal. The Run flag `cleaned` records the committed decision. If a parked directory remains, **Inspect** returns `cleanupPending: true` with `head` set to null, and `cleanWorkspace` reports a pending error even on repeat requests. Check the service log, permissions and free space. For a committed parent, **Retry removal** retries deletion without reopening the checkout. Once removal completes, inspecting the retired Workspace returns `cleanupPending: false` and repeating cleanup returns the existing Run. A failed restoration before commit also blocks cleanup. The service retries restoration at startup without overwriting replacements.

The service retires private provider transcripts, including reviewer and Parallel conversations, when the Workspace is cleaned. Successful Runs also have a seven-day transcript limit from completion, including those with a retained Workspace, Existing branch, Current checkout or no Workspace. Failed and cancelled Runs keep their transcripts until cleanup so they can retry. Explicit recovery protects transcripts from both policies. Recovery cannot restore data already removed. New conversations have a recorded owner and directory identity. On upgrade, the service only adopts unambiguous conversation keys recorded in `sessionStarted` events and skips replaced or newer directories. It never sweeps unknown directories by age or filename. Ordinary command scratch space is temporary, and disposable review and validation copies are released when their guards close.

SQLite keeps the Run snapshot, Attempts, execution logs, review reports, session identifiers, events and GitHub references for inspection and replay. The registered checkout and shared read-only SDK remain in place. To measure reclamation, compare the Run's Workspace and its recorded session directories before and after the normal sweep or **Clean up**. The history database will still occupy space.

## Verifying cleanup on Linux

Use an ordinary desktop account with the [Linux test prerequisites](linux.md#build). The sandbox uses GNU grep for the index check, Python 3.11 or newer for `hashlib.file_digest` and GNU coreutils `stat` with `%.9W` for file birth times. A filesystem without birth times cannot prove full replacement of a changed output by timestamps alone. Sandbox limits are 60 seconds per Git tree or fingerprint check and 45 seconds per offline artifact check. Cleanup repeats verification after parking. A timeout keeps the copy.

After preparing dependencies and the desktop build, run the full suite from the repository root. Offline Cargo requires the locked dependencies in the local cache.

```sh
python3 --version
stat --version | head -1
grep --version | head -1
python3 service/tests/workspace_artifacts.py
node --test scripts/delivery.test.mjs desktop/test/*.test.ts
cargo test --locked --offline --workspace
```

The `commands` tests exercise the 5,804-file fixture, both versions of the delivery script and an intervening Agent install. The `projects` and `agents` tests interrupt parent and Parallel removal with directory permissions. The `github` tests exercise broker evidence. These tests use private fixtures. For a retained Run on the Host, time **Inspect** separately and record `blocked`, `generated` and the dependency tree size. Use the normal sweep or **Clean up** and compare disk usage only after pending removal finishes. Confirm the Run events, reviews and PR references remain available.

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
