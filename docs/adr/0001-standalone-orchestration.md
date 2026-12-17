# Run workflows independently of T3 Code

Agent Graph owns workflow execution, run state, and recovery so users can start and manage work without T3 Code installed. It exposes workflow controls to optional clients such as T3 Code through MCP. This gives us control over recovery and remote access at the cost of maintaining our own agent integrations.

## Agent providers

The first release supports Codex, Claude Code, and Google Antigravity CLI (`agy`) through their local installations and existing subscription sign-ins on the execution host. Each agent step can select a provider, model, and reasoning effort supported by that model. A common provider interface keeps CLI-specific behavior out of the workflow engine and allows additional providers later.

## Agent sessions

Each execution of an agent step starts a fresh session by default, including each iteration of a loop. A workflow author can explicitly select an earlier step's session to resume. For example, a fix step can resume the implementation conversation with new review findings while each review starts independently.

## Live interaction

Desktop and mobile clients let users open a running session, follow responses, tool calls, and terminal output, and inspect completed conversations. Users can send follow-up instructions, answer questions and permission requests, and interrupt or redirect work. Each client exposes the controls supported by the session's provider, subject to the step's execution profile.
