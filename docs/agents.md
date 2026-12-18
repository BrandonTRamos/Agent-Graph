# Run an Agent Step

Register a Git repository in **Projects**. Create a Project Workflow and choose **Agent** in the editor. Select **Codex**, **Claude Code** or **Google Antigravity CLI** and check the Host's reported version, sign-in and available actions. Select a model and effort from the live catalog, a Read-only or Developer profile, an inline or shared Markdown Prompt and the expected outputs. The default output is a required string named `answer`. Give the agent enough context to work offline. Choose **Test run** and review the execution before approving it.

An example Developer Step follows. Change the model and effort if your Host lists different options.

```json
{
  "id": "implement",
  "agent": {
    "provider": "codex",
    "model": "gpt-6.3-astra",
    "effort": "high",
    "confirmTools": true
  },
  "profile": "developer",
  "prompt": "Fix {{ inputs.issue }}. Run tests, commit the change and report the commit ID.",
  "outputs": {
    "type": "object",
    "properties": { "answer": { "type": "string" } },
    "required": ["answer"]
  }
}
```

By default every Attempt starts fresh, including retries and Loop Iterations. To continue an earlier conversation, set `agent.resume` to the earlier Step ID, for example `"implement"`. The earlier Step must be on every incoming path in this invocation and have the same provider and profile. The service resumes only its recorded thread ID. Continuing a conversation also shares the intervening turns. Leave resume unset for independent reviews.

For a [repair Loop](reviews.md#repair-until-approved), choose **Resume this Step from the previous Iteration** or set `agent.resume` to `"loop.previous"`. The first pass starts fresh. Later passes can continue only the same Step’s successful session from the immediately preceding pass of this call. A skipped or unsuccessful Step supplies no session. The service never searches an enclosing Loop or another Run. Multi-Agent Review always starts independent sessions for new assessments.

## Follow and intervene

Select the Step in the Run graph. **Activity** shows completed messages, commands, terminal streams, Workspace status and commits, questions and results. **Data** includes the resolved Prompt and validated outputs. **Details** includes the session ID and model. For nested calls, inspect the Attempt under **Iterations**. The service owns the session while clients are disconnected.

- **Redirect** sends new instructions to a running Codex turn. Claude Code and Antigravity support replies between turns and cannot redirect mid-turn. **Reply** answers a question. **Interrupt** stops the session and fails the Attempt. **Cancel** stops the entire Run.
- With **Confirm each command**, allow or deny each exact shell request. Consent never grants more access than the selected profile. Use a separate Human Approval Gate when only a person may authorize work.
- A failed model check, invalid result or interrupted process cannot produce successful outputs. Inspect the Workspace before retrying. Active processes die with the service. The session ID and timeline survive restart. An interrupted Agent Step pauses for inspection because none of the three CLIs can reattach the terminated turn. After inspecting the Workspace, a person can retry in a new session or cancel. [Recovery rules](recovery.md) can request a corrected result in a new Attempt, pause for sign-in, or wait for a reported quota reset.

For a shared Prompt choose **Markdown file**, enter a relative path such as `prompts/implement.md` and create it, or use **Load Prompt and check impact**. Saving a shared Prompt updates it immediately. The impact list includes direct references and callers in saved Workflows, including registered projects calling Global Workflows. Unregistered projects and unreadable or malformed definitions cannot be enumerated reliably. The service checks the file contents and affected set for conflicts. Existing Runs keep their captured bytes.

## Host boundary

The Host looks for standalone x86-64 Linux binaries in `~/.local/bin`, `/usr/local/bin` and `/usr/bin`. Use **Refresh providers** or MCP `providers` to check installation, sign-in, models, efforts and actions. The service checks again before sending a Prompt and fails the Attempt on an unsupported selection. Refresh expired credentials through the selected CLI outside Agent Graph.

| Workflow provider | CLI | Existing sign-in | Model and effort discovery |
| --- | --- | --- | --- |
| `codex` | Codex | ChatGPT file in `CODEX_HOME` or `~/.codex` | App server model catalog |
| `claude` | Claude Code | Claude.ai OAuth in `~/.claude/.credentials.json` | Resolved model IDs and effort lists from initialization |
| `agy` | Antigravity | Google OAuth in `~/.gemini/antigravity-cli/antigravity-oauth-token` | Only exact IDs from `agy models` with an explicit effort suffix. For example, `gemini-4-hydrogen-low` requires `low`. |

The service reports the installed version when available. A version number never determines eligibility. The CLI must run in the sandbox, authenticate, list compatible models and speak the provider protocol. A release that changes these behaviors can fail during discovery or execution.

Keychain-only sign-in, API keys and unrestricted Agent profiles are unsupported. Account readiness cannot guarantee entitlement or remaining quota.

The Host checks the exact model and effort pair against the selected provider’s catalog before sending a Prompt. A conflicting model or effort reported by the CLI stops the Attempt. Claude Code and Antigravity may omit the effort from their streams. In that case the session records the requested CLI setting. The Host cannot independently confirm the effective effort.

A sign-in refusal pauses the Run. A structured rate-limit refusal schedules a retry using the reported reset time or a one-minute wait when the provider omits it. Free-form error text alone cannot trigger an automatic retry.

Each trusted provider controller runs under bubblewrap with a private home, read-only sign-in, its own session history and network access for provider communication. Its network is not destination-filtered. No Workspace, user config, plugins or shell are mounted. Seccomp blocks child processes while permitting worker threads. Native environment access is disabled. The service accepts structured requests for a Workspace shell, a question or a final JSON result. Only the service launches commands through the offline [Command Step sandbox](commands.md). No provider credential, service socket or controller filesystem enters that sandbox. Missing enforcement fails the Attempt.

Prompts, tool output and results can be sent to the provider and retained locally. Keep secrets out of repositories, instructions and public data. The provider's own transcript lives under the service's private state directory in `sessions`. [Workspace cleanup](workspaces.md#recovery-and-disk-usage) retires these transcripts when the Workspace is cleaned or seven days after success, whichever comes first. Recovered Runs keep their transcripts. Session IDs, filtered activity and validated outputs remain available in the timeline. The public timeline omits raw protocol frames, account details and stderr from the authenticated client. Recognizable credentials are filtered or rejected. Arbitrary encoded secrets cannot be identified reliably.

Claude Code uses restricted print mode with an empty tool list, strict MCP configuration and automatic denial of permission prompts. Only the schema response tool is accepted. The Antigravity controller requests the sandbox and applies [deny rules](https://antigravity.google/docs/permissions.md) for all file, command, URL and MCP access. It rejects native tool and subagent events. Both run with a private copy of just the provider sign-in, a separate transcript directory per conversation and the Host restrictions above. They require a matching model and session on the [structured stream](https://antigravity.google/docs/cli/headless.md), successful process exit and validated output. Only response activity, decoded actions and results enter the timeline. Raw JSON fragments can contain escaped secrets. Neither controller offers mid-turn steering or restart reattachment.

By default, the service limits each Attempt to 64 turns with a 30-minute deadline, each shell command to 120 seconds, and each incoming protocol line to 4 MiB. Each tool request and response can consume subscription usage. The scripted peer is enabled only for debug tests with `AGENT_GRAPH_TEST_PROVIDER=1`.

## Contract evidence

The separate [live delivery exercise](acceptance.md#live-github-delivery) used Codex for a real repair and two independent Claude Code sessions for read-only review. Both reviewers selected `claude-fable-5-2` with high effort requested.

On 2026-12-17 UTC, all four opt-in tests passed on `b0816f4b6c9ee8defce4ce13a4f546c21e8e0228` using the installed sign-ins. Each workflow ran through the service in a separate disposable repository. No review or delivery operation was requested.

`live_readiness` confirmed Codex sign-in. `live_codex` used Codex 0.178.0 with `gpt-6.3-astra` and `high` effort. Watch streamed a tool request, terminal output, tool completion, Workspace status and a validated result of `{"answer":"42"}`. The test read `42` from the new `answer` file in the private Developer Workspace and verified the original repository had no such file. The service cancelled the Run when Watch reported the same session ID on the resumed Step.

An earlier experiment with native dynamic tools returned a plausible answer without creating the file. That path was discarded. The successful check used service-executed structured requests. Live reply, redirect, individual tool consent, rate limits, expired login and crash recovery were not certified by the paid test. The scripted process exercises these cases separately. Desktop action coverage uses a scripted Watch endpoint.

Run the offline suite with `cargo test --locked --test agents`. To repeat these checks with subscription usage, run `cargo test --offline --locked --test agents live_ -- --ignored --test-threads=1`. Cargo's offline flag applies to dependency resolution. The installed CLIs still contact their providers.

### Claude Code and Antigravity live contracts

`live_claude` and `live_agy` used Read-only Workspaces. Each task asked the CLI to remember 42 and return a structured answer without using tools. A second Step explicitly resumed the conversation and asked for a confirmation question using the remembered value.

| CLI | Readiness and selection | Observed activity and controls |
| --- | --- | --- |
| Claude Code 2.1.351 | Signed in, `claude-haiku-5-5`, `low` | Watch showed validated `{"answer":"42"}` and a question containing 42 in the resumed session. Reply was available. Run cancelled while waiting. |
| Antigravity CLI 1.5.32 | Signed in, `gemini-4-hydrogen-low`, `low` | Watch showed validated `{"answer":"42"}` and a question containing 42 in the resumed session. Reply was available. Run cancelled while waiting. |

These checks verified the streamed Run state. The filtered test output did not retain individual response activity markers for these two CLIs. Efforts are the requested settings. Neither CLI supports mid-turn redirect. These checks did not exercise real commands, active process interruption, consent, replies, expired login or quota errors. Scripted peers cover those behaviors offline. To repeat one paid data check, run `cargo test --locked --test agents live_claude -- --ignored` or substitute `live_agy`.

The defaults above can be adjusted in the Step's `agent` object via `maxTurns` (1–256), `sessionTimeoutSeconds` and `toolTimeoutSeconds` (1–86400 each). The Host caps a tool request at the remaining session budget. Exact CLI versions stay pinned until new versions pass the live contract. Claude and Antigravity stream the provider and turn number in place of raw response content because those frames can contain private protocol and authentication data. Questions, tool evidence and validated results remain inspectable.
