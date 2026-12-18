"""Disposable Codex stdio peer. No real account, network or workspace."""
import json
import os

# Exercise controller restrictions using disposable, credential-free data.
try:
    if os.fork() == 0:
        os._exit(1)
    raise RuntimeError("controller could fork")
except PermissionError:
    pass
assert not os.path.exists("/workspace")
assert not os.path.exists("/home/auth.json")

import sys

def send(**frame):
    print(json.dumps(frame), flush=True)

for line in sys.stdin:
    req = json.loads(line)
    method = req.get("method")
    p = req.get("params")
    if method == "initialize":
        result = {"userAgent":"agent_graph/9.0.0-preview.1"}
    elif method == "account/read":
        result = {"account":{"type":"chatgpt","email":"private@example.org"}}
    elif method == "model/list":
        result = {"data":[{"model":"fixture","supportedReasoningEfforts":[{"reasoningEffort":"high"}]}]}
    elif method in ("thread/start","thread/resume"):
        import uuid
        thread=p.get("threadId") or str(uuid.uuid4())
        result={"thread":{"id":thread},"model":p["model"],"reasoningEffort":p["config"]["model_reasoning_effort"],"sandbox":{"type":"readOnly"},"approvalPolicy":"never"}
    elif method == "turn/start":
        turn=str(uuid.uuid4())
        prompt=p["input"][0]["text"]
        send(id=req["id"],result={"turn":{"id":turn}})
        scope={"threadId":thread,"turnId":turn}
        send(method="item/completed",params=dict(scope,item={"type":"agentMessage","phase":"commentary","text":"Checking the request."}))
        if prompt=="hold":
            steer=json.loads(next(sys.stdin))
            assert steer["method"]=="turn/steer" and steer["params"]["expectedTurnId"]==turn
            prompt=steer["params"]["input"][0]["text"]
            send(id=steer["id"],result={"turnId":turn})
        if prompt in ("expired","quota"):
            if prompt=="quota":
                send(method="account/rateLimits/updated",params={"rateLimits":{"primary":{"usedPercent":100,"resetsAt":2000000000}}})
            info="unauthorized" if prompt=="expired" else "rateLimitExceeded"
            error={"message":"private@example.org","codexErrorInfo":info}
            send(method="turn/completed",params={"threadId":thread,"turn":{"id":turn,"status":"failed","error":error}})
            continue
        if prompt=="reroute":
            send(method="model/rerouted",params=scope)
        if prompt.startswith("Implement an Agent Graph feature"):
            # The feature names one move per pass: "Plan: commit,build,reject".
            # The commit subject carries the move to the stubbed build, test and reviewers.
            attempt=int(prompt.split("\nAttempt ",1)[1].split(".",1)[0])
            move=prompt.split("Plan: ",1)[1].split("\n",1)[0].split(",")[attempt-1]
            implementing=move
            if move=="bogus":
                action={"action":"finish","text":json.dumps({"head":"e"*40,"title":"Deliver","body":"Never committed"})}
            elif move=="same":
                action={"action":"workspace_shell","text":"git rev-parse HEAD"}
            else:
                edit="echo "+str(attempt)+" > pass; git add pass; "
                if move=="delivery":
                    edit+="mkdir -p scripts; echo 'import test from \"node:test\";import assert from \"node:assert/strict\";test(\"candidate\",()=>assert.equal(2+2,5))' > scripts/candidate.test.mjs; git add scripts/candidate.test.mjs; "
                elif move=="reject":
                    edit+="if test -f scripts/candidate.test.mjs; then echo 'import test from \"node:test\";import assert from \"node:assert/strict\";test(\"candidate\",()=>assert.equal(2+2,4))' > scripts/candidate.test.mjs; git add scripts/candidate.test.mjs; fi; "
                if move in ("bad", "fixed"):
                    # Check the real uncommitted edit before staging it. The later
                    # Workflow Command must still be able to certify its outputs.
                    edit="""export LD_LIBRARY_PATH=/sdk/lib NODE_OPTIONS=--disable-wasm-trap-handler
file=$(node -e 'const f=require("./service/tests/fixtures/delivery-quality.json");require("fs").writeFileSync(f.path,f.%s);console.log(f.path)')
code=0
scripts/quality-offline >/tmp/precheck || code=$?
test "$code" = %d
test ! -e target/quality
git add -- "$file"
""" % (move, 1 if move=="bad" else 0)
                elif move in ("interrupt", "dirty", "move"):
                    # Exercise real verification while ESLint reads the committed config.
                    fault={
                        "interrupt": 'process.kill(process.pid, "SIGTERM");',
                        "dirty": 'import { writeFileSync } from "node:fs"; writeFileSync("left", "dirty");',
                        "move": 'import { execFileSync } from "node:child_process"; execFileSync("git", ["reset", "--soft", "HEAD^"]);',
                    }[move]
                    edit="echo '"+fault+"' >> desktop/eslint.config.mjs; git add desktop/eslint.config.mjs; "
                action={"action":"workspace_shell","text":
                        "set -e; "+edit+
                        "git -c user.name=Test -c user.email=test@example.org commit -qm '"+move+" "+str(attempt)+"'; git rev-parse HEAD"}
        elif "implementing" in globals() and prompt.startswith("Workspace tool result"):
            output=json.loads(prompt.split(": ",1)[1])
            assert output["exitCode"]==0
            action={"action":"finish","text":json.dumps({"head":output["stdout"].strip(),"title":"Deliver","body":"Pass "+implementing})}
        elif prompt.startswith("Review assignment\n") and json.loads(prompt.splitlines()[1])["reviewer"] in ("deliveryA","deliveryB"):
            judging=json.loads(prompt.splitlines()[1])
            action={"action":"workspace_shell","text":"git log -1 --format=%s"}
        elif "judging" in globals() and prompt.startswith("Workspace tool result"):
            output=json.loads(prompt.split(": ",1)[1])
            report={k:judging[k] for k in ("reviewer","base","head")}
            if output["stdout"].startswith("reject"):
                report.update(verdict="requestChanges",rationale="Rejected the pass",
                              findings=[dict(location="pass:1",severity="high",evidence="The commit asks to be rejected")])
            else:
                report.update(verdict="approve",findings=[],rationale="Checked "+judging["area"].split("\n",1)[0])
            action={"action":"finish","text":json.dumps(report)}
        elif prompt.startswith("Iteration ") and "#482 Prevent duplicate exports" in prompt:
            repair=True
            if "CI requires an audit marker" in prompt:
                body="if (!atomic_exchange(&keys[user], 1)) jobs++;"
                isolation="request_export(1); if (jobs != 2) return 2;"
            elif "The key omits the user ID" in prompt:
                body="if (!atomic_exchange(&keys[user], 1)) jobs++;"
                isolation="request_export(1); if (jobs != 2) return 2;"
            elif "Expected jobs.length to be 1\nReceived 2" in prompt:
                body="if (!atomic_exchange(&keys[0], 1)) jobs++;"
                isolation=""
            else:
                body="int found = keys[0]; pthread_barrier_wait(&observed); if (!found) { keys[0] = 1; jobs++; }"
                isolation=""
            action={"action":"workspace_shell","text":
                    ("echo fixed > audit; git add audit; " if "CI requires an audit marker" in prompt else "")+
                    "echo 'void request_export(int user) { "+body+" }' > export.h; "+
                    "echo '"+isolation+"' > isolation.h; git add export.h isolation.h; "+
                    "git -c user.name=Test -c user.email=test@example.org commit -qm candidate; git rev-parse HEAD"}
        elif "repair" in globals() and prompt.startswith("Workspace tool result"):
            output=json.loads(prompt.split(": ",1)[1])
            assert output["exitCode"]==0
            action={"action":"finish","text":json.dumps({"head":output["stdout"].strip()})}
        elif prompt.startswith("Review assignment\n") and json.loads(prompt.splitlines()[1])["reviewer"] in ("autoA","autoB"):
            assignment=json.loads(prompt.splitlines()[1])
            report={k:assignment[k] for k in ("reviewer","base","head")}
            report.update(verdict="approve",findings=[],rationale="No issues")
            action={"action":"finish","text":json.dumps(report)}
        elif prompt.startswith("Review assignment\n"):
            assignment=json.loads(prompt.splitlines()[1])
            assert len(assignment["prior"])=={"independent":0,"critic":1,"adjudicator":2}[assignment["role"]]
            if assignment["reviewer"] == "isolation":
                action={"action":"workspace_shell","text":
                        'test "$(git rev-parse HEAD)" = '+assignment["head"]+
                        ' && grep atomic_exchange export.h && ! (echo forbidden > export.h)'}
            else:
                action={"action":"workspace_shell","text":
                    'test "$(git rev-parse HEAD)" = '+assignment["head"]+
                    ' && test "$(cat export)" = "key without user" && ! (echo forbidden > export)'}
        elif "assignment" in globals() and prompt.startswith("Workspace tool result"):
            assert '"exitCode":0' in prompt
            action={"action":"question","text":"Verdict?"}
        elif "assignment" in globals():
            report={k:assignment[k] for k in ("reviewer","base","head")}
            report.update(verdict=prompt,findings=[],rationale="Checked "+assignment["area"])
            if assignment["role"]=="adjudicator":
                report.update(rationale="Dismissed the first finding because the caller scopes the key")
            if assignment["role"]=="critic":
                report.update(critique="I disagree with the first report")
            if prompt=="requestChanges":
                report["findings"]=[dict(location="export:1",severity="high",evidence="Missing user ID")]
                if assignment["reviewer"]=="isolation":
                    report["findings"]=[dict(location="src/export.ts:18",severity="high",
                                             evidence="The key omits the user ID. Include it and add a two-user test.")]
            if prompt in ("stale","wrongIdentity"):
                report.update(verdict="approve")
                if prompt=="stale":
                    report.update(head=assignment["base"])
                else:
                    report.update(reviewer="one")
            if prompt=="noFindings":
                report.update(verdict="requestChanges")
            if prompt=="emptyEvidence":
                report.update(verdict="requestChanges",findings=[dict(location="export:1",severity="high",evidence=" ")])
            if prompt=="missing":
                send(method="turn/completed",params={"threadId":thread,"turn":{"id":turn,"status":"completed"}})
                continue
            action={"action":"finish","text":"{" if prompt=="malformed" else json.dumps(report)}
        elif prompt=="sensitive":
            action={"action":"finish","text":json.dumps({"answer":"value","password":"planted-canary"})}
        elif prompt=="bad":
            action={"action":"finish","text":"{}"}
        elif prompt=="question":
            action={"action":"question","text":"Proceed?"}
        elif prompt=="try write":
            action={"action":"workspace_shell","text":"echo bad > forbidden"}
        elif prompt.startswith("Workspace tool result") and '"exitCode":0' not in prompt:
            action={"action":"finish","text":json.dumps({"answer":"blocked"})}
        elif prompt.startswith("Resolve the integration conflict"):
            action={"action":"workspace_shell","text":"echo resolved > src/test.c; git add src/test.c; git commit -m resolved"}
        elif prompt.startswith("shell: "):
            action={"action":"workspace_shell","text":prompt[7:]}
        elif prompt=="write":
            action={"action":"workspace_shell","text":"env; test ! -e /home/auth.json; echo 42 > answer"}
        else:
            if prompt.startswith("Workspace tool result"):
                assert '"exitCode":0' in prompt
                prompt="write"
            action={"action":"finish","text":json.dumps({"answer":prompt})}
        send(method="item/completed",params=dict(scope,item={"type":"agentMessage","text":json.dumps(action)}))
        send(method="turn/completed",params={"threadId":thread,"turn":{"id":turn,"status":"completed"}})
        continue
    else:
        continue
    send(id=req["id"],result=result)
