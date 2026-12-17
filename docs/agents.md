# Run an Agent Step

Register a Git repository in **Projects**. Create a Project Workflow and choose **Agent** in the editor. Check the Host's Codex version and sign-in. Select a model and effort from the live catalog, a Read-only or Developer profile, an inline or shared Markdown Prompt and the expected outputs. The default output is a required string named `answer`. Give the agent enough context to work offline. Choose **Test run** and review the execution before approving it.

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

Every Attempt starts fresh, including retries and Loop Iterations. To continue an earlier conversation, set `agent.resume` to the earlier Step ID, for example `"implement"`. The earlier Step must be on every incoming path in this invocation and have the same provider and profile. The service resumes only its recorded thread ID. Continuing a conversation also shares the intervening turns. Leave resume unset for independent reviews.

## Follow and intervene

Select the Step in the Run graph. **Activity** shows completed messages, commands, terminal streams, Workspace status and commits, questions and results. **Data** includes the resolved Prompt and validated outputs. **Details** includes the session ID and model. For nested calls, inspect the Attempt under **Iterations**. The service owns the session while clients are disconnected.

- **Redirect** sends new instructions to the current provider turn. **Reply** answers a question. **Interrupt** stops the session and fails the Attempt. **Cancel** stops the entire Run.
- With **Confirm each command**, allow or deny each exact shell request. Consent never grants more access than the selected profile. Use a separate Human Approval Gate when only a person may authorize work.
- A failed model check, invalid result or interrupted process cannot produce successful outputs. Inspect the Workspace before retrying. Active processes die with the service. The session ID and timeline survive restart. An interrupted Codex turn pauses for inspection because this provider cannot reattach it. Cancel after inspecting the Workspace. [Recovery rules](recovery.md) can request a corrected result in a new Attempt, pause for sign-in, or wait for a reported quota reset.

For a shared Prompt choose **Markdown file**, enter a relative path such as `prompts/implement.md` and create it, or use **Load Prompt and check impact**. Saving a shared Prompt updates it immediately. The impact list includes direct references and callers in saved Workflows, including registered projects calling Global Workflows. Unregistered projects and unreadable or malformed definitions cannot be enumerated reliably. The service checks the file contents and affected set for conflicts. Existing Runs keep their captured bytes.

## Host boundary

This adapter targets the standalone x86-64 Linux Codex CLI 0.178.0 in `~/.local/bin`, `/usr/local/bin` or `/usr/bin`. It uses the installed ChatGPT file sign-in from `CODEX_HOME` or `~/.codex`. Refresh expired credentials through Codex outside Agent Graph. Keychain-only sign-in, API keys, other versions and unrestricted Agent profiles are unsupported. Account readiness cannot guarantee entitlement or remaining quota.

The trusted app-server client runs under bubblewrap with a private home, read-only sign-in, its own session history and network access for provider communication. Its network is not destination-filtered. No Workspace, user config, plugins or shell are mounted. Seccomp blocks child processes while permitting worker threads. Native environment access is disabled. The service accepts structured requests for a Workspace shell, a question or a final JSON result. Only the service launches commands through the offline [Command Step sandbox](commands.md). No provider credential, service socket or controller filesystem enters that sandbox. Missing enforcement fails the Attempt.

Prompts, tool output and results can be sent to the provider and retained locally. Keep secrets out of repositories, instructions and public data. The provider's own transcript lives under the service's private state directory in `sessions`. The public timeline omits raw protocol frames, account details and stderr from the authenticated client. Recognizable credentials are filtered or rejected. Arbitrary encoded secrets cannot be identified reliably.

The adapter limits each Attempt to 64 turns with a 30-minute deadline, each shell command to 120 seconds, and each incoming protocol line to 4 MiB. Each tool request and response can consume subscription usage. The scripted peer is enabled only for debug tests with `AGENT_GRAPH_TEST_PROVIDER=1`.

## Contract evidence

On 2026-12-17 UTC, the disposable service test used the installed Codex 0.178.0 ChatGPT sign-in and selected `gpt-6.3-astra` with `high` effort. It observed a tool request, terminal output, tool completion, Workspace status and a validated result of `{"answer":"42"}`. The test read `42` from the new file in the private Workspace and verified the original repository had no such file. The next Agent Step resumed the same thread and the service cancelled it after the new turn started. No push or delivery operation was requested.

An earlier experiment with native dynamic tools returned a plausible answer without creating the file. That path was discarded. The successful check used service-executed structured requests. Live reply, redirect, individual tool consent, rate limits, expired login and crash recovery were not certified by the paid test. The scripted process exercises these cases separately. Desktop action coverage uses a scripted Watch endpoint.

Run the offline suite with `cargo test --locked --test agents`. To intentionally spend subscription usage on the disposable live contract, run `cargo test --locked --test agents live_ -- --ignored --nocapture`.
