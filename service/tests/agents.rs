mod common;
use common::*;
use serde_json::{Value, json};
use tempfile::TempDir;

#[tokio::test]
async fn readiness_separates_installation_account_and_exact_model_efforts() {
    let state = TempDir::new().unwrap();
    let _service = launch_configured(&state, None, true, |cmd| {
        cmd.env_clear().env("AGENT_GRAPH_TEST_PROVIDER", "1");
    });
    let r = request(&state, json!({"op":"providers"})).await;
    assert_eq!(r["codex"]["installed"], false, "{r}");
    assert_eq!(r["scripted"]["signedIn"], true, "{r}");
    assert_eq!(
        r["scripted"]["models"][0],
        json!({"id":"fixture","efforts":["high"]})
    );
    assert!(!r.to_string().contains("private@example.org"));
}

#[tokio::test]
#[ignore = "requires installed Codex sign-in"]
async fn live_readiness() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let mut c = connect(&state, json!({"op":"providers"})).await;
    let r = live_receive(&mut c).await;
    println!("{}", r["codex"]);
    assert_eq!(r["codex"]["signedIn"], true);
}
async fn live_receive(c: &mut Client) -> Value {
    use futures_util::StreamExt;
    let msg = tokio::time::timeout(std::time::Duration::from_secs(90), c.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    serde_json::from_str(msg.to_text().unwrap()).unwrap()
}
use std::{fs, path::Path, process::Command};

fn git(path: &Path, args: &[&str]) -> String {
    let out = Command::new("/usr/bin/git")
        .env_clear()
        .env("PATH", "/usr/bin")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .current_dir(path)
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.org"])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap().trim().into()
}

struct Fixture {
    state: TempDir,
    repo: TempDir,
    _service: Service,
}
impl Fixture {
    async fn new(live: bool) -> Self {
        let state = TempDir::new().unwrap();
        let service = launch_configured(&state, None, true, |cmd| {
            if !live {
                cmd.env_clear().env("AGENT_GRAPH_TEST_PROVIDER", "1");
            }
            cmd.env("PATH", "/usr/bin:/bin")
                .env("GH_TOKEN", "synthetic-delivery-token")
                .env("AWS_SECRET_ACCESS_KEY", "synthetic-deploy-credential")
                .env("SSH_AUTH_SOCK", "/run/user/synthetic");
        });
        let repo = TempDir::new().unwrap();
        git(repo.path(), &["init", "-b", "main", "--template="]);
        fs::create_dir(repo.path().join("src")).unwrap();
        fs::write(
            repo.path().join("src/test.c"),
            "#include <stdio.h>\nint main(){puts(\"PASS\");}",
        )
        .unwrap();
        git(repo.path(), &["add", "."]);
        git(repo.path(), &["commit", "-m", "base"]);
        let r = request(&state, json!({"op":"registerProject","path":repo.path()})).await;
        assert_eq!(r["project"]["id"], 1, "{r}");
        Self {
            state,
            repo,
            _service: service,
        }
    }
    async fn run(&self, steps: Value) -> Value {
        let source = json!({"file":"test.workflow.json","project":self.repo.path()});
        let def = json!({"version":1,"name":"Build","inputs":{"type":"object","properties":{}},"steps":steps});
        let reply = request(
            &self.state,
            json!({"op":"saveWorkflow","source":source,"definition":def}),
        )
        .await;
        assert!(reply["revision"].is_string(), "{reply}");
        let start = request(
            &self.state,
            json!({"op":"startWorkflow","source":source,"inputs":{}}),
        )
        .await;
        let run = &start["run"];
        assert_eq!(run["authorization"]["pending"]["kind"], "start", "{start}");
        let reply=request(&self.state,json!({"op":"decide","id":run["id"],"decision":run["authorization"]["pending"]["id"],"approve":true,"reason":"Disposable project"})).await;
        assert!(reply["run"].is_object(), "{reply}");
        reply["run"].clone()
    }
    async fn watch(&self) -> Client {
        connect(&self.state, json!({"op":"watch","after":0})).await
    }
    async fn done(&self) -> Value {
        let mut client = self.watch().await;
        loop {
            let msg = receive(&mut client).await;
            let run = &msg["runs"][0];
            if !run["finishedAt"].is_null() {
                return run.clone();
            }
        }
    }
}
fn agent(id: &str, prompt: &str) -> Value {
    json!({"id":id,"profile":"developer","agent":{"provider":"scripted","model":"fixture","effort":"high"},"prompt":prompt,
 "outputs":{"type":"object","properties":{"answer":{"type":"string"}},"required":["answer"],"additionalProperties":false}})
}
#[tokio::test]
async fn tools_only_touch_private_workspace_and_resume_is_explicit() {
    let f = Fixture::new(false).await;
    let mut first = agent("first", "write");
    first["next"] = json!([{"to":"second"}]);
    let mut second = agent("second", "fresh");
    second["next"] = json!([{"to":"third"}]);
    let mut third = agent("third", "resume {{ steps.first.outputs.answer }}");
    third["agent"]["resume"] = json!("first");
    f.run(json!([first, second, third])).await;
    let run = f.done().await;
    assert_eq!(run["status"], "succeeded", "{run}");
    let a = |i: usize| &run["steps"][i]["attempts"][0];
    assert_eq!(a(2)["outputs"]["answer"], "resume write");
    assert!(a(0)["session"]["id"].is_string());
    assert_ne!(a(0)["session"]["id"], a(1)["session"]["id"]);
    assert_eq!(a(0)["session"]["id"], a(2)["session"]["id"]);
    assert!(!f.repo.path().join("answer").exists());
    assert_eq!(
        fs::read_to_string(Path::new(run["workspace"]["path"].as_str().unwrap()).join("answer"))
            .unwrap(),
        "42\n"
    );
    let frame = receive(&mut f.watch().await).await;
    for kind in [
        "sessionStarted",
        "agentMessage",
        "agentTool",
        "agentTerminal",
        "agentChanges",
        "agentResult",
    ] {
        assert!(
            frame["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["kind"] == kind),
            "{kind} {frame}"
        );
    }
    assert!(!frame.to_string().contains("synthetic-delivery"));
}

#[tokio::test]
#[ignore = "uses installed Codex sign-in and subscription in a disposable repository"]
async fn live_codex() {
    let f = Fixture::new(true).await;
    let mut first = agent(
        "implement",
        "Disposable test. Use workspace_shell exactly once to run: echo 42 > answer && cat answer . Do nothing else. Return answer as string 42.",
    );
    first["agent"] = json!({"provider":"codex","model":"gpt-6.3-astra","effort":"high"});
    first["next"] = json!([{"to":"resume"}]);
    let mut second = agent(
        "resume",
        "Disposable cancellation test. Use workspace_shell for sleep 30 then return answer as string done.",
    );
    second["agent"] = first["agent"].clone();
    second["agent"]["resume"] = json!("implement");
    f.run(json!([first, second])).await;
    let mut c = f.watch().await;
    let mut activity = Vec::new();
    loop {
        let frame = live_receive(&mut c).await;
        let run = &frame["runs"][0];
        for event in frame["events"].as_array().unwrap() {
            let kind = event["kind"].as_str().unwrap();
            println!("{} {kind}", event["stepId"]);
            if kind == "agentMessage" {
                println!("{}", event["data"]["text"]);
            }
            if event["stepId"] == "implement" {
                activity.push(kind.to_owned());
            }
        }
        assert_eq!(
            run["status"],
            "running",
            "{:?}",
            run["steps"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s["attempts"][0]["error"].clone())
                .collect::<Vec<_>>()
        );
        let a = &run["steps"][0]["attempts"][0];
        let b = &run["steps"][1]["attempts"][0];
        if b["session"]["id"].is_string() {
            let reply = request(&f.state, json!({"op":"cancel","id":run["id"]})).await;
            assert_eq!(reply["run"]["status"], "cancelled");
            assert_eq!(a["session"]["id"], b["session"]["id"]);
            assert_eq!(a["outputs"]["answer"], "42");
            assert_eq!(
                fs::read_to_string(
                    Path::new(run["workspace"]["path"].as_str().unwrap()).join("answer")
                )
                .unwrap(),
                "42\n"
            );
            assert!(!f.repo.path().join("answer").exists());
            for kind in ["agentTool", "agentTerminal", "agentResult"] {
                assert!(activity.iter().any(|s| s == kind));
            }
            println!(
                "Codex {} {} {} answer=42, same session resumed and cancelled",
                a["session"]["version"], a["session"]["model"], a["session"]["effort"]
            );
            break;
        }
    }
}

#[path = "common/bridge.rs"]
mod bridge;
impl Fixture {
    async fn until(&self, action: &str) -> Value {
        let mut c = self.watch().await;
        loop {
            let r = receive(&mut c).await;
            let run = &r["runs"][0];
            assert_eq!(run["status"], "running", "{run}");
            let session = &run["steps"][0]["attempts"][0]["session"];
            if session["actions"]
                .as_array()
                .is_some_and(|a| a.contains(&json!(action)))
            {
                return session.clone();
            }
        }
    }
}
#[tokio::test]
async fn scoped_session_actions_never_elevate_read_only_tools() {
    let f = Fixture::new(false).await;
    let mut step = agent("review", "question");
    step["profile"] = json!("readOnly");
    step["agent"]["confirmTools"] = json!(true);
    let run = f.run(json!([step])).await;
    let session = f.until("reply").await;
    let source = &run["snapshot"]["source"];
    let observer = bridge::Client::connect(&f.state, source, false, "observe").await;
    let supervisor = bridge::Client::connect(&f.state, source, false, "override").await;
    let args = json!({"id":run["id"],"turn":session["turn"],"action":"reply","text":"try write"});
    assert!(observer.call("sessionAction", args.clone()).await["error"].is_string());
    assert!(supervisor.call("sessionAction", args.clone()).await["run"].is_object());
    let confirm = f.until("allow").await;
    assert!(supervisor.call("sessionAction", args).await["error"].is_string());
    let r = request(
        &f.state,
        json!({"op":"sessionAction","id":run["id"],"turn":confirm["turn"],"action":"allow"}),
    )
    .await;
    assert!(r["run"].is_object(), "{r}");
    let done = f.done().await;
    assert_eq!(
        done["steps"][0]["attempts"][0]["outputs"]["answer"], "blocked",
        "{done}"
    );
    assert!(
        !Path::new(run["workspace"]["path"].as_str().unwrap())
            .join("forbidden")
            .exists()
    );
}

#[tokio::test]
async fn failure_diagnostics_never_publish_invalid_results_or_private_details() {
    for (prompt, expected) in [
        ("bad", "Invalid agent result"),
        ("expired", "Sign in"),
        ("quota", "rate limit"),
        ("reroute", "substitution"),
        ("unsupported", "Unsupported model"),
    ] {
        let f = Fixture::new(false).await;
        let mut step = agent("test", prompt);
        // Exercise terminal diagnostics with correction retries disabled.
        if prompt == "bad" {
            step["recovery"] = json!({"invalidOutput":{"maxRetries":0}});
        }
        if prompt == "unsupported" {
            step["agent"]["effort"] = json!("ultra");
        }
        f.run(json!([step])).await;
        let mut client = f.watch().await;
        let run = loop {
            let msg = receive(&mut client).await;
            let run = &msg["runs"][0];
            if run["status"] != "running" || run["retryAt"].is_number() {
                break run.clone();
            }
        };
        let attempt = &run["steps"][0]["attempts"][0];
        match prompt {
            "expired" => assert_eq!(run["status"], "paused"),
            "quota" => assert_eq!(run["retryAt"], 2_000_000_000_000_i64),
            _ => assert_eq!(run["status"], "failed", "{prompt}"),
        }
        assert!(attempt["outputs"].is_null());
        assert!(
            attempt["error"].as_str().unwrap().contains(expected),
            "{attempt}"
        );
        let events = receive(&mut f.watch().await).await;
        assert!(!events.to_string().contains("private@example.org"));
    }
}

#[tokio::test]
async fn shared_prompt_edits_show_consumers_preserve_snapshot_and_respect_grant_scope() {
    let f = Fixture::new(false).await;
    let source = json!({"project":f.repo.path(),"file":"test.workflow.json"});
    let author = bridge::Client::connect(&f.state, &source, true, "none").await;
    let target = json!({"source":source,"file":"prompts/shared.md"});
    let mut create = target.clone();
    create["text"] = json!("old");
    let created = author.call("prompt", create).await;
    assert!(created["revision"].is_string(), "{created}");
    let mut step = agent("one", "");
    step.as_object_mut().unwrap().remove("prompt");
    step["promptFile"] = target["file"].clone();
    let steps = json!([step]);
    let def = json!({"version":1,"name":"Shared","inputs":{"type":"object","properties":{}},"steps":steps});
    for file in ["test.workflow.json", "consumer.workflow.json"] {
        let save=request(&f.state,json!({"op":"saveWorkflow","source":{"file":file,"project":f.repo.path()},"definition":def})).await;
        assert!(save["revision"].is_string(), "{save}");
    }
    let start = request(
        &f.state,
        json!({"op":"startWorkflow","source":source,"inputs":{}}),
    )
    .await;
    let mut edit = target.clone();
    edit["op"] = json!("prompt");
    let impact = request(&f.state, edit.clone()).await;
    assert_eq!(
        impact["workflows"],
        json!(["consumer.workflow.json", "test.workflow.json"]),
        "{impact}"
    );
    edit["revision"] = impact["revision"].clone();
    edit["text"] = json!("new");
    let mut args = edit.clone();
    args.as_object_mut().unwrap().remove("op");
    let writer = bridge::Client::connect(&f.state, &source, true, "none").await;
    assert!(writer.call("prompt", args).await["error"].is_string());
    assert!(request(&f.state, edit.clone()).await["revision"].is_string());
    assert!(request(&f.state, edit).await["error"].is_string());
    let run = &start["run"];
    request(&f.state,json!({"op":"decide","id":run["id"],"decision":run["authorization"]["pending"]["id"],"approve":true,"reason":"Frozen prompt"})).await;
    let done = f.done().await;
    assert_eq!(done["steps"][0]["attempts"][0]["outputs"]["answer"], "old");
}

#[tokio::test]
async fn interrupt_and_service_restart_retain_identity_without_replaying_the_turn() {
    for crash in [false, true] {
        let mut f = Fixture::new(false).await;
        let run = f.run(json!([agent("implement", "question")])).await;
        let session = f.until("reply").await;
        if crash {
            drop(f._service);
            f._service = launch(&f.state);
        } else {
            let r=request(&f.state,json!({"op":"sessionAction","id":run["id"],"turn":session["turn"],"action":"interrupt"})).await;
            assert!(r["run"].is_object(), "{r}");
        }
        let done = if crash {
            let msg = receive(&mut f.watch().await).await;
            let run = &msg["runs"][0];
            assert_eq!(run["status"], "paused");
            assert_eq!(
                run["steps"][0]["attempts"][0]["recovery"]["category"],
                "sessionUnavailable"
            );
            let attempt = request(&f.state, json!({"op":"resume","id":run["id"]})).await;
            assert!(attempt["error"].as_str().unwrap().contains("reattach"));
            run.clone()
        } else {
            f.done().await
        };
        let a = &done["steps"][0]["attempts"][0];
        assert_eq!(a["session"]["id"], session["id"]);
        assert_eq!(a["session"]["actions"], json!([]));
        assert!(
            a["error"].as_str().unwrap().contains("Session interrupted"),
            "{a}"
        );
    }
}

#[tokio::test]
async fn redirect_only_reaches_current_turn() {
    let f = Fixture::new(false).await;
    let run = f.run(json!([agent("task", "hold")])).await;
    let session = f.until("redirect").await;
    let r=request(&f.state,json!({"op":"sessionAction","id":run["id"],"turn":session["turn"],"action":"redirect","text":"revised"})).await;
    assert!(r["run"].is_object(), "{r}");
    assert_eq!(
        f.done().await["steps"][0]["attempts"][0]["outputs"]["answer"],
        "revised"
    );
}

#[tokio::test]
async fn nested_json_credential_is_rejected_before_history_or_streams() {
    let f = Fixture::new(false).await;
    f.run(json!([agent("implement", "sensitive")])).await;
    let done = f.done().await;
    assert_eq!(done["status"], "failed");
    let frame = receive(&mut f.watch().await).await;
    assert!(!frame.to_string().contains("planted-canary"));
}

#[tokio::test]
async fn global_prompt_impact_includes_registered_project_callers() {
    let f = Fixture::new(false).await;
    let source = json!({"file":"review.workflow.json"});
    let prompt = json!({"op":"prompt","source":source,"file":"review.md"});
    let mut create = prompt.clone();
    create["text"] = json!("check");
    assert!(request(&f.state, create).await["revision"].is_string());
    let record = json!({"type":"object","properties":{}});
    let mut def = json!({"version":1,"name":"Review","inputs":record,"result":{},"outputs":record,"steps":[{"id":"review","promptFile":"review.md","result":{},"outputs":record}]});
    let save = request(
        &f.state,
        json!({"op":"saveWorkflow","source":source,"definition":def}),
    )
    .await;
    assert!(save["revision"].is_string(), "{save}");
    def["steps"] = json!([{"id":"call","subworkflow":{"file":"review.workflow.json","scope":"global","inputs":{}},"outputs":record}]);
    let project = json!({"file":"caller.workflow.json","project":f.repo.path()});
    let save = request(
        &f.state,
        json!({"op":"saveWorkflow","source":project,"definition":def}),
    )
    .await;
    assert!(save["revision"].is_string(), "{save}");
    let impact = request(&f.state, prompt).await;
    assert!(
        impact["workflows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item.as_str().unwrap().ends_with("caller.workflow.json")),
        "{impact}"
    );
}

#[tokio::test]
async fn a_retry_without_resume_gets_a_new_conversation_and_stale_input_is_refused() {
    let f = Fixture::new(false).await;
    let run = f.run(json!([agent("retry", "question")])).await;
    let original = f.until("reply").await;
    let cancel = request(&f.state, json!({"op":"cancel","id":run["id"]})).await;
    assert_eq!(
        cancel["run"]["steps"][0]["attempts"][0]["session"]["actions"],
        json!([])
    );
    let retry = request(&f.state, json!({"op":"retry","id":run["id"]})).await;
    assert_eq!(retry["run"]["status"], "running", "{retry}");
    let mut c = f.watch().await;
    loop {
        let frame = receive(&mut c).await;
        let attempts = &frame["runs"][0]["steps"][0]["attempts"];
        if attempts[1]["session"]["actions"]
            .as_array()
            .is_some_and(|a| a.contains(&json!("reply")))
        {
            assert_ne!(attempts[1]["session"]["id"], original["id"]);
            let stale=request(&f.state,json!({"op":"sessionAction","id":run["id"],"turn":original["turn"],"action":"reply","text":"old"})).await;
            assert!(stale["error"].is_string());
            let reply=request(&f.state,json!({"op":"sessionAction","id":run["id"],"turn":attempts[1]["session"]["turn"],"action":"reply","text":"new"})).await;
            assert!(reply["run"].is_object());
            break;
        }
    }
    assert_eq!(
        f.done().await["steps"][0]["attempts"][1]["outputs"]["answer"],
        "new"
    );
}

#[tokio::test]
async fn repeated_call_keeps_frozen_prompts_and_one_fresh_conversation_per_iteration() {
    let f = Fixture::new(false).await;
    let body = agent("review", "iteration {{ loop.index }}");
    let outputs = body["outputs"].clone();
    let source = json!({"project":f.repo.path(),"file":"review.workflow.json"});
    let def = json!({"version":1,"name":"Review","inputs":{"type":"object","properties":{}},"steps":[body],"outputs":outputs,"result":{"answer":"{{ steps.review.outputs.answer }}"}});
    let saved = request(
        &f.state,
        json!({"op":"saveWorkflow","source":source,"definition":def}),
    )
    .await;
    assert!(saved.get("revision").is_some(), "{saved}");
    request(
        &f.state,
        json!({"op":"setTrust","source":source,"trust":"trusted"}),
    )
    .await;
    f.run(json!([{"id":"loop","subworkflow":{"scope":"project","file":"review.workflow.json","inputs":{}},"loop":{"until":{"ref":"loop.index","equals":2}},"outputs":outputs}])).await;
    let done = f.done().await;
    assert_eq!(done["status"], "succeeded", "{done}");
    let calls = &done["steps"][0]["iterations"];
    let first = &calls[0]["steps"][0]["attempts"][0];
    let second = &calls[1]["steps"][0]["attempts"][0];
    assert_eq!(first["outputs"]["answer"], "iteration 1");
    assert_eq!(second["outputs"]["answer"], "iteration 2");
    assert_ne!(first["session"]["id"], second["session"]["id"]);
}

#[tokio::test]
async fn malformed_agent_result_requests_correction_without_repeating_a_completed_step() {
    let f = Fixture::new(false).await;
    let mut first = agent("base", "fresh");
    first["next"] = json!([{"to":"review"}]);
    let mut review = agent("review", "bad");
    review["recovery"] = json!({"invalidOutput":{"maxRetries":1,"delaySeconds":1}});
    f.run(json!([first, review])).await;
    let run = f.done().await;
    assert_eq!(run["status"], "succeeded");
    let attempts = &run["steps"][1]["attempts"];
    assert_eq!(attempts[0]["status"], "failed");
    assert_eq!(attempts[0]["recovery"]["category"], "invalidOutput");
    assert!(
        attempts[1]["outputs"]["answer"]
            .as_str()
            .unwrap()
            .contains("Correct")
    );
    assert_eq!(run["steps"][0]["attempts"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn only_an_explicit_continuation_uses_the_same_step_in_the_previous_iteration() {
    let f = Fixture::new(false).await;
    let mut implement = agent("implement", "Fix {{ loop.index }}");
    implement["agent"]["resume"] = json!("loop.previous");
    implement["next"] = json!([{"to":"independent"}]);
    let independent = agent("independent", "fresh");
    let source = json!({"file":"body.workflow.json","project":f.repo.path()});
    let body = json!({"name":"Repair","version":1,"inputs":{"type":"object","properties":{}},
        "steps":[implement,independent],"outputs":independent["outputs"],"result":{"answer":"{{ steps.implement.outputs.answer }}"}});
    let save = request(
        &f.state,
        json!({"op":"saveWorkflow","source":source,"definition":body}),
    )
    .await;
    assert!(save["revision"].is_string(), "{save}");
    request(
        &f.state,
        json!({"op":"setTrust","source":source,"trust":"trusted"}),
    )
    .await;
    f.run(json!([{"id":"repair","subworkflow":{"scope":"project","file":"body.workflow.json","inputs":{}},
        "loop":{"until":{"ref":"loop.index","equals":2}},"outputs":body["outputs"]}])).await;
    let run = f.done().await;
    assert_eq!(run["status"], "succeeded", "{run}");
    let passes = &run["steps"][0]["iterations"];
    let id = |i: usize, s: usize| &passes[i]["steps"][s]["attempts"][0]["session"]["id"];
    assert!(id(0, 0).is_string());
    assert_eq!(id(0, 0), id(1, 0));
    assert_ne!(id(0, 1), id(1, 1));
    assert_ne!(id(0, 0), id(1, 1));
}
