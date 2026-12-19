# Run a Command Step

Register a Git checkout in **Projects**. Create a Project Workflow for that directory. Select **Command** in the visual editor, then choose an Execution Profile, executable, individual arguments, working directory, public environment variables and timeout. Save and use **Test run**. Review the frozen execution and approve only the intended work.

A Command needs a registered Project Workflow. The service runs it in the Run’s generated private Workspace. The default directory is its root. Use a relative directory without symlinks or parent traversal. An executable receives its arguments literally. The editor starts with `sh`, `-ec` and `pwd` as three separate fields. Replace the last field to write a shell script, or change the executable and arguments to run a tool directly.

A Command inside a [Loop](workflows.md#loops) shares the Run’s private Workspace with every pass. Each pass uses the frozen command and profile from the Run snapshot. Select **Iterations** on the Loop to inspect earlier Attempts. Command events in **Activity** identify the Iteration, Step and Attempt.

Each Attempt shows live standard output and standard error in **Activity**, the selected profile, command and allowed resources in **Details**, and the result in **Data**. The service continues while the app is closed. Cancellation and restart wait for sandbox teardown. Bubblewrap records its namespace identity in the service’s private state directory. The service uses Linux pidfds to wait for the matching namespace init to reap its descendants before recovery. An interrupted command fails after service restart. Inspect the retained Workspace before retrying. A retry starts another Attempt in the same Workspace and can repeat effects.

See [Recover a Run](recovery.md) for failure categories, retry schedules and repair routes.

In Workflow JSON, a Developer Command can declare `"disposableOutputs": ["target/debug", "web/dist"]` inside `command`. List up to 32 separate, non-overlapping directories relative to the Workspace root, even when `cwd` points elsewhere. Use only dedicated ignored directories that the Command creates. Repeat the same directory on subsequent Commands that refresh it. The entire Workflow, including all Loop bodies, shares one set of output directories. For example, if one Command declares `target/npm-cache`, another can declare `target/npm-cache` or `target/debug`, but declaring `target` would overlap and fail validation. Parallel integration validation already uses a temporary copy and rejects `disposableOutputs`. Avoid shared directories containing inputs, drafts or any files you want to keep. See [Workspace cleanup](workspaces.md#ignored-files-and-offline-builds) for the verification and retention rules.

**Upgrade order.** Install the updated service before starting the revised `implement-feature.workflow.json`. Older services reject `disposableOutputs`. Review the changed Workflow revision and any revision-bound approvals or grants before the next Run.

To pass a string reference as data, enable **Resolve string references in AG_ variables** on a Read-only or Developer Step. For example, set `"resolveEnvironment": true` and `"environment": {"AG_HEAD": "{{ steps.implement.outputs.head }}"}` inside `command`. Each mapped value must be a complete string reference. The service validates availability, resolves it once and records the result in the Attempt’s resources. Arguments remain literal. Quote variables in shell scripts. The [repair example](reviews.md#repair-until-approved) deliberately runs the supplied build and test strings as shell programs, so only map trusted command inputs there.

With resolution enabled, the literal `AG_TEST_CONTEXT=service-v1` requests [Run and Attempt correlation](feature-tests.md#command-interface-for-suite-authors). The Attempt records the JSON string sent to the Command. With resolution disabled the value stays literal. A reference whose result happens to be `service-v1` is also plain data.

The service reserves `agent-graph-offline-tests` for the [isolated Linux test Command](offline-tests.md#command-contract-for-integration). Its resources show the read-only input, Linux image and project SDK, combined receipt pin, loopback network, nested user namespaces and resource limits. A missing pin cannot start the launcher. Parallel writer validation cannot use this command or its probe, including when resuming a Run saved by an older service.

## Example Step

This example requires a committed `src/test.c` with a C entry point. The generated binary remains in the private Workspace.

```json
{
  "id": "check",
  "profile": "developer",
  "command": {
    "argv": ["sh", "-ec", "gcc test.c -o test && ./test"],
    "cwd": "src",
    "environment": { "MODE": "unit" },
    "timeoutSeconds": 60
  },
  "outputs": {
    "type": "object",
    "properties": {
      "stdout": { "type": "string" },
      "stderr": { "type": "string" },
      "exitCode": { "type": "integer" },
      "durationMs": { "type": "integer" },
      "timedOut": { "type": "boolean" }
    },
    "required": ["stdout", "stderr", "exitCode", "durationMs", "timedOut"]
  }
}
```

A nonzero exit fails the Attempt. To route a known error to a repair Step, put an explicit exit-code condition first in **Routes**, for example `{"to":"repair","when":{"ref":"steps.check.outputs.exitCode","equals":1}}`. Multiple leading exit-code equality rules are supported. The repair Step can reference `{{ steps.check.outputs.stderr }}`. An unmatched failure stops the Run even if it has a default success route. A timeout records `timedOut: true`, a null exit code and partial diagnostics. It stops before output consumption. A program returning 124 has a real exit code and is distinct from a timeout.

## Host support

Restricted profiles use bubblewrap, private namespaces, no inherited environment, a pinned Workspace directory, selected system executables and libraries, private temporary storage and a seccomp filter inherited by descendants. There is no network, Host socket access, credential injection or mounting of the Host home. Read-only and Developer can run repository code, including shell programs, within these same restrictions. Their tool lists describe the Host binaries exposed. Source files and Git history inside the Workspace are readable. Keep secrets out of repositories.

| Profile | Access |
| --- | --- |
| Read-only | Read private files and Git history. Run shell commands, Git and basic analysis tools. Writes are confined to scratch space. |
| Developer | Also write the private checkout and Git metadata, use Host-selected toolchains, test and commit. No original checkout, remote or shared refs. |
| Custom | Choose read-only or writable Workspace access and one or more of `cat`, `ls`, `grep`, `sleep`, `wc`, `mkdir`, `cp` and `touch`. Select a listed executable directly. Child creation is denied. |
| Maintainer and Deployment | Blocked before payload execution. Use [built-in GitHub Steps](github.md) for scoped repository access. For scoped deployments, use a [TypeScript Step](scripts.md#deploy-through-a-host-adapter). |
| Full access | Can reach Host files, credentials and network outside Workflow controls. Requires a separate human decision even under Trusted. Applies to the Run unless remembered for the exact execution revision. |

For a custom profile set `profile` to an object such as `{"workspace":"readOnly","tools":["ls"],"subprocesses":false,"network":false,"credentials":[]}`. Custom grants of subprocesses, other tools, network or credentials are unsupported. The service rejects unsupported combinations and missing enforcement without fallback.

Environment names use uppercase letters, digits and underscores. `HOME`, `PWD`, `PATH` and `LD_*` are reserved. Custom profiles allow only `MODE`, `CI` and `AG_*`. Command settings and inputs are public Run data. Recognizable credential literals are rejected. The service filters credential-bearing lines before publishing or retaining output. Arbitrary unlabeled or encoded values cannot be recognized reliably. Never pass a secret as a public value.

Output is streamed by complete lines, plus any final fragment. Each stream has a 256 KiB limit. The timeout defaults to 300 seconds and accepts 1 through 86400. Limits apply to file size, address space and open descriptors. These controls do not provide aggregate CPU, memory, disk or process quotas.

## Reusing the execution boundary

The service entry point is `execution::run`. Pass a verified private Workspace, the frozen profile, a validated command object, the Run's authorization and a cancellation/output callback. The callback receives `None` at cancellation checkpoints or a channel and filtered text. Returning an error terminates the sandbox. The result carries both streams, duration, timeout and exit status. Keep authorization and validation in the coordinator. A provider or script requiring additional runtimes, interactive input, trusted credential access or network mediation needs separate support before launch. Never fall back to a direct Host process.

### Developer toolchains

The service owner can set `AGENT_GRAPH_DEVELOPER_TOOLS=gcc,make,python3,sed,node` in the service environment. Omitting the variable selects installed GCC and make. An empty list keeps only the base utilities and Git. Unknown bundles and missing selected binaries block launch. Select only what the project needs. These are Host settings, never Workflow paths. GCC uses the distribution compiler major and matching x86-64 helpers. Python uses the distribution standard library. Node uses the installed private runtime. Dependencies must be available offline inside the Workspace. Scratch and caches are ephemeral. No host package cache, login or network is shared.

Developer Command and Agent Attempts record a filtered Git diff summary against their starting commit and a porcelain status list including untracked and ignored artifacts. These are best-effort file summaries, without file contents. If inspection fails, the panel omits unavailable fields. They never authorize a merge or count as validation.

### Offline SDK export

For this repository's offline quality checks, follow [Stage and verify the Agent Graph SDK](quality.md#offline-developer-sdk). The smaller starter below is for projects providing their own dependencies.

For Rust and npm on x86-64 Ubuntu, run `scripts/stage-offline-sdk.sh` as the service user with the rustup GNU toolchain and standalone Node 22.24.0 distribution (including npm) on PATH. The script creates a new private `$XDG_STATE_HOME/agent-graph/developer-sdk` (default `~/.local/state/agent-graph/developer-sdk`). It copies compiler binaries, Rust libraries, Node and npm. It refuses to overwrite an existing directory. Stop the user unit and move the old export aside before refreshing it.

Create `~/.config/agent-graph/developer.env` with `AGENT_GRAPH_DEVELOPER_TOOLS=gcc,sdk` and restart the user unit. Include make or other bundles as needed. Every Developer Step can read its project’s entire SDK. The owner may instead stage a dedicated mode 0700 directory with other offline tools in `bin` and supporting files. Never put secrets, account configuration, cache directories, home directories or other mounts there. Tools must work with the exposed libraries or carry their own runtimes. Only the dedicated directory is mounted read-only at `/sdk`. Its bin directory follows the system tools on PATH. A missing, symlinked or nonprivate directory blocks execution.

Use path dependencies or vendor crates and their Cargo source configuration in the repository before starting a Run. Use offline npm packages or vendored local modules for npm scripts. Cargo and npm default to offline mode. Network access remains blocked by the kernel. This bundle allows anonymous Unix sequenced-packet and stream pairs for Cargo and Node child setup while blocking socket creation for external endpoints, bind and connect. It retains the same process limits and private scratch space. Large builds and projects needing additional native libraries may require a tailored export. This does not provision the dependencies for rebuilding Agent Graph itself.


For Node builds that reserve large virtual address ranges, set `AGENT_GRAPH_SDK_LARGE_BUILDS=1` in the same Host environment file. For Developer commands with the SDK mounted, this raises the per-process address-space limit from 2 GiB to 16 GiB and the open file limit from 256 to 4,096. Bundlers such as Rollup can then read many modules concurrently. Other profiles keep the existing limits. Restart the service after changing these settings.

### Select an SDK per project

The Host can give registered projects different toolchains and offline dependencies. Keep the `sdk` bundle enabled and omit the separate `node` bundle so the system Node binary does not take precedence. In `~/.config/agent-graph/developer.env`, add one line with the canonical checkout paths shown by the project registry. The single quotes preserve the JSON in systemd’s environment file.

```ini
AGENT_GRAPH_PROJECT_SDKS='{"/home/alex/Agent-Graph":"agent-graph","/home/alex/Podcasts":"podcasts"}'
```

Under `$XDG_STATE_HOME/agent-graph` (default `~/.local/state/agent-graph`), stage each verified export as a separate directory owned by the service user with mode 0700.

| Registered project | Directory mounted at `/sdk` |
| --- | --- |
| `/home/alex/Agent-Graph` | `developer-sdk-agent-graph` |
| `/home/alex/Podcasts` | `developer-sdk-podcasts` |
| Any unmapped project, or no mapping configured | `developer-sdk` |

Names accept 1–64 ASCII letters, digits, hyphens or underscores. The service uses the registered source for isolated Workspaces, current checkouts and retained output verification. A branch, Workflow or Step environment cannot select another export. A malformed map blocks SDK mounts. A missing, symlinked or nonprivate selected directory fails without falling back to another SDK.

Drain active Runs before changing mappings. Keep the previous directories and settings, restart the user service and verify each project with a Developer Command such as `node --version`. To roll back, restore the previous mapping and restart. Retained Workspace inspection uses the current mapping, so keep the matching export available for older Runs.
