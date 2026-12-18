"""Credential-free stand-ins for Claude Code and agy print protocols."""
import json
import os
import sys

assert not os.path.exists("/workspace")
assert not os.path.exists("/home/.claude/.credentials.json")
assert not os.path.exists("/home/.gemini/antigravity-cli/antigravity-oauth-token")
try:
    if os.fork() == 0:
        os._exit(1)
    raise RuntimeError("controller could fork")
except PermissionError:
    pass

cli = sys.argv[1]
args = sys.argv[2:]
if args == ["--version"]:
    print("42.7.1 (Claude Code)" if cli == "claude" else "agy v7.2.3")
elif args[0] in ("auth", "login") and "SIGNED_OUT" in os.environ:
    print(json.dumps(dict(loggedIn=False, email="private@example.org")))
    sys.exit(1)
elif args == ["auth", "status", "--json"]:
    print(json.dumps(dict(loggedIn=True, authMethod="claude.ai", apiProvider="firstParty", email="private@example.org")))
elif args == ["login", "--status"]:
    print("Signed in as private@example.org")
elif args == ["models"]:
    print("fixture-high\tFixture (High)")
    print("automatic\tOrchestrator")
    print("sk-planted-canary-high\tPrivate")
else:
    request = json.load(sys.stdin)
    if request.get("type") == "control_request":
        model = dict(resolvedModel="fixture", supportedEffortLevels=["high"])
        print(json.dumps(dict(type="control_response", response=dict(request_id="catalog", response=dict(models=[model, dict(model,resolvedModel="sk-planted-canary")])))))
    else:
        import uuid
        model = args[args.index("--model") + 1]
        assert args[args.index("--effort") + 1] == "high"
        assert "--json-schema" in args
        sid = args[args.index("--resume") + 1] if "--resume" in args else str(uuid.uuid4())
        prompt = request["message"]["content"].split("Task or follow-up:\n", 1)[1]
        def emit(**frame):
            print(json.dumps(frame), flush=True)
        source = str(uuid.uuid4()) if prompt == "foreign" else sid
        effort = "low" if prompt == "changed effort" else "high"
        if prompt == "reroute":
            model = "different"
        if cli == "claude":
            assert "--restricted" in args and args[args.index("--tools") + 1] == ""
            emit(type="system", subtype="init", session_id=sid, model=model, effort=effort, tools=["StructuredOutput"], mcp_servers=[])
            actual = "different" if prompt == "changed model" else model
            emit(type="assistant", session_id=source, message=dict(model=actual, content=[dict(type="text", text="private@example.org")]))
        else:
            assert "--sandbox" in args
            assert "read_file(*)" in json.loads(args[args.index("--settings")+1])["permissions"]["deny"]
            emit(event="init", conversation_id=sid, init=dict(model=model, effort=effort, permission_mode="request-review"))
            emit(event="step_update", step_update=dict(conversation_id=source, step_type="agent_response", text_delta="private@example.org"))
        if prompt in ("expired", "quota"):
            reason = "authentication_failed" if prompt == "expired" else "rate_limit"
            if cli == "claude":
                if prompt == "quota":
                    emit(type="rate_limit_event", session_id=sid, rate_limit_info=dict(status="rejected", resetsAt=2000000000))
                emit(type="assistant", session_id=sid, error=reason, message=dict(content=[dict(text="private@example.org")]))
            else:
                emit(event="result", result=dict(status="ERROR", error=reason, message="private@example.org", conversation_id=sid))
            sys.exit(1)
        if prompt == "hold":
            import signal
            signal.pause()
        if prompt.startswith("Review assignment\n"):
            assignment = json.loads(prompt.splitlines()[1])
            assert cli == "claude" and "--resume" not in args
            assert assignment["area"] == "Concurrency"
            assert assignment["prior"] == [] and assignment["role"] == "independent"
            if assignment["reviewer"] == "concurrency":
                assert "atomic_exchange" in prompt
            else:
                assert assignment["reviewer"] == "two"
                assert "+key without user" in prompt and "uncommitted" not in prompt
            action = dict(action="question", text="Verdict?")
        elif prompt == "approve repair":
            assert "--resume" in args
            action = dict(action="workspace_shell", text=(
                'grep -q atomic_exchange export.h && ! (echo forbidden > export.h) && '
                'echo repaired && git rev-list --max-parents=0 HEAD && git rev-parse HEAD'))
        elif prompt.startswith("Workspace tool result") and "repaired" in prompt:
            result = json.loads(prompt.split(": ", 1)[1])
            assert result["exitCode"] == 0
            _, base, head = result["stdout"].splitlines()
            report = dict(reviewer="concurrency", base=base, head=head, verdict="approve",
                          findings=[], rationale="Atomic insertion prevents duplicate jobs")
            action = dict(action="finish", text=json.dumps(report))
        elif prompt == "approve concurrency":
            assert "--resume" in args
            action = dict(action="workspace_shell", text='! (echo forbidden > export) && echo pinned && git rev-parse HEAD^ HEAD')
        elif prompt.startswith("Workspace tool result") and "pinned" in prompt:
            result = json.loads(prompt.split(": ", 1)[1])
            assert result["exitCode"] == 0
            _, base, head = result["stdout"].splitlines()
            report = dict(reviewer="two", base=base, head=head, verdict="approve",
                          findings=[], rationale="Checked Concurrency")
            action = dict(action="finish", text=json.dumps(report))
        elif prompt == "question":
            action=dict(action="question", text="Proceed?")
        elif prompt == "try write":
            action=dict(action="workspace_shell", text="echo bad > forbidden")
        elif prompt == "invalid action":
            action=None
        elif prompt == "bad":
            action=dict(action="finish", text="{}")
        elif prompt == "write":
            action=dict(action="workspace_shell", text="env; test ! -e /home/.claude/.credentials.json; test ! -e /home/.gemini/antigravity-cli/antigravity-oauth-token; echo 42 > answer")
        else:
            if prompt.startswith("Workspace tool result"):
                prompt="write" if '"exitCode":0' in prompt else "blocked"
            action=dict(action="finish", text=json.dumps(dict(answer=prompt)))
        if cli == "claude":
            emit(type="result", session_id=sid, is_error=False, subtype="success", structured_output=action)
        else:
            emit(event="result", result=dict(status="SUCCESS", conversation_id=sid, structured_output=action))
