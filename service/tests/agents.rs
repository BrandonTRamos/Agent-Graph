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
    for id in ["claude", "agy"] {
        assert_eq!(r[id]["installed"], false, "{r}");
        assert!(r[id]["reason"].as_str().unwrap().contains("Install"));
        let ready = &r[format!("scripted-{id}")];
        assert_eq!(ready["signedIn"], true, "{r}");
        assert_eq!(
            ready["version"],
            if id == "agy" { "v7.2.3" } else { "42.7.1" }
        );
        assert_eq!(
            ready["models"][0],
            json!({"id":(if id=="agy"{"fixture-high"}else{"fixture"}),"efforts":["high"]})
        );
        assert!(
            ready["actions"]
                .as_array()
                .unwrap()
                .contains(&json!("interrupt"))
        );
        assert!(
            !ready["actions"]
                .as_array()
                .unwrap()
                .contains(&json!("redirect"))
        );
        assert!(ready["limitations"].as_str().unwrap().contains("redirect"));
    }
    assert_eq!(r["scripted"]["signedIn"], true, "{r}");
    assert_eq!(r["scripted"]["version"], "9.0.0-preview.1");
    assert_eq!(
        r["scripted"]["models"][0],
        json!({"id":"fixture","efforts":["high"]})
    );
    assert!(!r.to_string().contains("private@example.org"));
    assert!(!r.to_string().contains("planted-canary"));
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
use std::{fs, path::Path};

struct Fixture {
    state: TempDir,
    repo: TempDir,
    _service: Service,
}
impl Fixture {
    async fn new(live: bool) -> Self {
        Self::at(live, None).await
    }
    async fn at(live: bool, now: Option<i64>) -> Self {
        let state = TempDir::new().unwrap();
        let service = launch_configured(&state, None, true, |cmd| {
            if !live {
                cmd.env_clear().env("AGENT_GRAPH_TEST_PROVIDER", "1");
            }
            if let Some(at) = now {
                cmd.env("AGENT_GRAPH_TEST_NOW_MS", at.to_string());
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
    controls("codex").await;
}
#[tokio::test]
async fn claude_controls() {
    controls("claude").await
}
#[tokio::test]
async fn agy_controls() {
    controls("agy").await
}
async fn controls(provider: &str) {
    let f = Fixture::new(false).await;
    let mut step = fixture_step(provider, "review", "question");
    step["profile"] = json!("readOnly");
    step["agent"]["confirmTools"] = json!(true);
    let run = f.run(json!([step])).await;
    let session = f.until("reply").await;
    let source = &run["snapshot"]["source"];
    let observer = bridge::Client::connect(&f.state, source, false, "observe").await;
    let supervisor = bridge::Client::connect(&f.state, source, false, "override").await;
    if provider != "codex" {
        let catalog = observer.call("providers", json!({})).await;
        let selected = &catalog[format!("scripted-{provider}")];
        assert!(
            selected["limitations"]
                .as_str()
                .unwrap()
                .contains("redirect")
        );
        assert!(!catalog.to_string().contains("private@example.org"));
    }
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
    failures("codex").await;
}
#[tokio::test]
async fn claude_failures() {
    failures("claude").await
}
#[tokio::test]
async fn agy_failures() {
    failures("agy").await
}
async fn failures(provider: &str) {
    for (prompt, expected) in [
        ("bad", "Invalid agent result"),
        ("expired", "Sign in"),
        ("quota", "rate limit"),
        ("reroute", "substitution"),
        ("unsupported", "Unsupported model"),
        ("unknown model", "Unsupported model"),
    ] {
        let f = Fixture::at(false, Some(1000)).await;
        let mut step = fixture_step(provider, "test", prompt);
        // Exercise terminal diagnostics with correction retries disabled.
        if prompt == "bad" {
            step["recovery"] = json!({"invalidOutput":{"maxRetries":0}});
        }
        if prompt == "unsupported" {
            step["agent"]["effort"] = json!("ultra");
        } else if prompt == "unknown model" {
            step["agent"]["model"] = json!("Fixture");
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
            "expired" => {
                assert_eq!(run["status"], "paused");
                assert_eq!(attempt["recovery"]["category"], "authentication");
            }
            "quota" => {
                let expected = if provider == "agy" {
                    61_000
                } else {
                    2_000_000_000_000_i64
                };
                assert_eq!(run["retryAt"], expected);
                assert_eq!(attempt["recovery"]["category"], "rateLimit");
                assert_eq!(attempt["recovery"]["resetAt"], expected);
            }
            _ => assert_eq!(run["status"], "failed", "{prompt}"),
        }
        assert!(attempt["outputs"].is_null());
        assert!(
            attempt["error"].as_str().unwrap().contains(expected),
            "{attempt}"
        );
        let events = receive(&mut f.watch().await).await;
        assert!(!events.to_string().contains("private@example.org"));
        if matches!(prompt, "expired" | "quota") {
            let kind = if prompt == "expired" {
                "interventionRequired"
            } else {
                "retryScheduled"
            };
            assert!(
                events["events"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|event| event["kind"] == kind && event["recovery"] == attempt["recovery"])
            );
        }
        if matches!(prompt, "unsupported" | "unknown model") {
            assert!(attempt["session"].is_null());
        }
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
    for provider in ["codex", "claude", "agy"] {
        for crash in [false, true] {
            let mut f = Fixture::new(false).await;
            let run = f
                .run(json!([fixture_step(provider, "implement", "question")]))
                .await;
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
                let retried = request(&f.state, json!({"op":"retry","id":run["id"]})).await;
                assert_eq!(
                    retried["run"]["steps"][0]["attempts"][1]["status"], "running",
                    "{retried}"
                );
                run.clone()
            } else {
                f.done().await
            };
            let a = &done["steps"][0]["attempts"][0];
            assert_eq!(done["steps"][0]["attempts"].as_array().unwrap().len(), 1);
            assert_eq!(a["session"]["provider"], session["provider"]);
            assert_eq!(a["session"]["id"], session["id"]);
            assert!(a["outputs"].is_null());
            if provider != "codex" {
                assert!(!a["error"].as_str().unwrap().contains("Codex"), "{a}");
            }
            assert_eq!(a["session"]["actions"], json!([]));
            assert!(
                a["error"].as_str().unwrap().contains("Session interrupted"),
                "{a}"
            );
        }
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
async fn prompt_impact_lists_the_workflows_beside_the_prompt() {
    let f = Fixture::new(false).await;
    let source = json!({"file":"review.workflow.json"});
    let prompt = json!({"op":"prompt","source":source,"file":"review.md"});
    let mut create = prompt.clone();
    create["text"] = json!("check");
    assert!(request(&f.state, create).await["revision"].is_string());
    let record = json!({"type":"object","properties":{}});
    for file in ["review.workflow.json", "second.workflow.json"] {
        let def = json!({"version":1,"name":"Review","inputs":record,"steps":[{"id":"review","promptFile":"review.md","result":{},"outputs":record}]});
        let save = request(
            &f.state,
            json!({"op":"saveWorkflow","source":{"file":file},"definition":def}),
        )
        .await;
        assert!(save["revision"].is_string(), "{save}");
    }
    let impact = request(&f.state, prompt).await;
    let listed: Vec<_> = impact["workflows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item.as_str().unwrap().rsplit('/').next().unwrap())
        .collect();
    assert!(listed.contains(&"second.workflow.json"), "{impact}");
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
async fn each_loop_pass_gets_one_fresh_conversation() {
    let f = Fixture::new(false).await;
    let mut body = agent("review", "iteration {{ loop.index }}");
    body["next"] = json!([{"to":"loop","when":{"ref":"loop.index","equals":1}}]);
    f.run(json!([{"id":"loop","loop":{"maxIterations":2,"steps":[body]}}]))
        .await;
    let done = f.done().await;
    assert_eq!(done["status"], "succeeded", "{done}");
    let passes = &done["steps"][0]["iterations"];
    let first = &passes[0]["steps"][0]["attempts"][0];
    let second = &passes[1]["steps"][0]["attempts"][0];
    assert_eq!(first["outputs"]["answer"], "iteration 1");
    assert_eq!(second["outputs"]["answer"], "iteration 2");
    assert_ne!(first["session"]["id"], second["session"]["id"]);
}

#[tokio::test]
async fn malformed_agent_result_requests_correction_without_repeating_a_completed_step() {
    for (provider, prompt) in [
        ("codex", "bad"),
        ("claude", "invalid action"),
        ("agy", "invalid action"),
    ] {
        let f = Fixture::new(false).await;
        let mut first = agent("base", "fresh");
        first["next"] = json!([{"to":"review"}]);
        let mut review = fixture_step(provider, "review", prompt);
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
}

#[tokio::test]
#[ignore = "uses installed Claude Code sign-in and subscription"]
async fn live_claude() {
    live_data("claude", "claude-haiku-5-5", "low").await
}

#[tokio::test]
#[ignore = "uses installed Antigravity sign-in and subscription"]
async fn live_agy() {
    live_data("agy", "gemini-4-hydrogen-low", "low").await
}

async fn live_data(provider: &str, model: &str, effort: &str) {
    let f = Fixture::new(true).await;
    let mut c = connect(&f.state, json!({"op":"providers"})).await;
    let r = live_receive(&mut c).await;
    let ready = &r[provider];
    println!(
        "{provider} version={} signedIn={} model={model} effort={effort} reason={}",
        ready["version"], ready["signedIn"], ready["reason"]
    );
    assert_eq!(ready["signedIn"], true);
    assert!(
        ready["models"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["id"] == model && m["efforts"].as_array().unwrap().contains(&json!(effort)))
    );
    let mut first = agent(
        "data",
        "Simple data test. No tools. Remember the number 42. Return action finish with text containing the JSON object with answer equal to the string 42.",
    );
    first["profile"] = json!("readOnly");
    first["agent"] = json!({"provider":provider,"model":model,"effort":effort});
    first["next"] = json!([{"to":"resume"}]);
    let mut next = first.clone();
    next["id"] = json!("resume");
    next["agent"]["resume"] = json!("data");
    next["prompt"] = json!(
        "No tools. Use action question to ask me to confirm the number I told you to remember, including that number in the question."
    );
    next.as_object_mut().unwrap().remove("next");
    f.run(json!([first, next])).await;
    let mut c = f.watch().await;
    loop {
        let frame = live_receive(&mut c).await;
        let run = &frame["runs"][0];
        for event in frame["events"].as_array().unwrap() {
            println!("{} {}", event["stepId"], event["kind"]);
        }
        let a = &run["steps"][0]["attempts"][0];
        let b = &run["steps"][1]["attempts"][0];
        assert_eq!(run["status"], "running", "{} {}", a["error"], b["error"]);
        if b["session"]["actions"]
            .as_array()
            .is_some_and(|actions| actions.contains(&json!("reply")))
        {
            assert_eq!(a["outputs"], json!({"answer":"42"}));
            assert_eq!(a["session"]["id"], b["session"]["id"]);
            assert!(b["session"]["request"].as_str().unwrap().contains("42"));
            let cancel = request(&f.state, json!({"op":"cancel","id":run["id"]})).await;
            assert_eq!(cancel["run"]["status"], "cancelled");
            println!("{provider} answer=42, remembered on resume, question waiting, Run cancelled");
            break;
        }
    }
}

fn fixture_step(provider: &str, id: &str, prompt: &str) -> Value {
    let mut s = agent(id, prompt);
    if provider == "codex" {
        return s;
    }
    s["agent"]["provider"] = json!(format!("scripted-{provider}"));
    if provider == "agy" {
        s["agent"]["model"] = json!("fixture-high");
    }
    s
}
#[tokio::test]
async fn print_sessions_retain_only_explicit_context_and_broker_tools() {
    for provider in ["claude", "agy"] {
        let f = Fixture::new(false).await;
        let mut first = fixture_step(provider, "one", "write");
        first["next"] = json!([{"to":"two"}]);
        let mut second = fixture_step(provider, "two", "fresh");
        second["next"] = json!([{"to":"three"}]);
        let mut third = fixture_step(provider, "three", "resume {{ steps.one.outputs.answer }}");
        third["agent"]["resume"] = json!("one");
        f.run(json!([first, second, third])).await;
        let run = f.done().await;
        let a = |i: usize| &run["steps"][i]["attempts"][0];
        assert_eq!(run["status"], "succeeded", "{provider} {}", a(0)["error"]);
        assert_ne!(a(0)["session"]["id"], a(1)["session"]["id"]);
        assert_eq!(a(0)["session"]["id"], a(2)["session"]["id"]);
        assert_eq!(a(2)["outputs"]["answer"], "resume write");
        assert!(!f.repo.path().join("answer").exists());
        assert_eq!(
            fs::read_to_string(
                Path::new(run["workspace"]["path"].as_str().unwrap()).join("answer")
            )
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
                "{provider} {kind}"
            );
        }
        assert!(!frame.to_string().contains("synthetic-delivery"));
        assert!(!frame.to_string().contains("private@example.org"));
        assert!(
            frame["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["kind"] == "agentMessage"
                    && e["data"]["turnNumber"] == 2
                    && e["data"]["provider"] == provider)
        );
    }
}

#[tokio::test]
async fn print_sessions_block_redirect_and_cancel_or_interrupt_active_streams() {
    for provider in ["claude", "agy"] {
        for interrupt in [false, true] {
            let f = Fixture::new(false).await;
            let run = f.run(json!([fixture_step(provider, "task", "hold")])).await;
            let session = f.until("interrupt").await;
            assert_eq!(session["actions"], json!(["interrupt"]));
            let invalid=request(&f.state,json!({"op":"sessionAction","id":run["id"],"turn":session["turn"],"action":"redirect","text":"different"})).await;
            assert!(invalid["error"].is_string());
            if interrupt {
                let r=request(&f.state,json!({"op":"sessionAction","id":run["id"],"turn":session["turn"],"action":"interrupt"})).await;
                assert!(r["run"].is_object(), "{r}");
            } else {
                let cancel = request(&f.state, json!({"op":"cancel","id":run["id"]})).await;
                assert_eq!(cancel["run"]["status"], "cancelled");
            }
            let done = f.done().await;
            let a = &done["steps"][0]["attempts"][0];
            assert_eq!(a["session"]["actions"], json!([]));
            assert!(a["outputs"].is_null());
            if interrupt {
                assert!(a["error"].as_str().unwrap().contains("Session interrupted"));
            }
        }
    }
}

#[tokio::test]
async fn reject_reported_selection_changes_even_if_structured_output_is_valid() {
    for (provider, prompt) in [
        ("claude", "changed model"),
        ("claude", "changed effort"),
        ("agy", "changed effort"),
    ] {
        let f = Fixture::new(false).await;
        f.run(json!([fixture_step(provider, "work", prompt)])).await;
        let run = f.done().await;
        let a = &run["steps"][0]["attempts"][0];
        assert_eq!(run["status"], "failed", "{provider} {prompt}");
        assert!(a["outputs"].is_null());
        assert!(a["error"].as_str().unwrap().contains("substitution"));
    }
}

#[tokio::test]
async fn reject_foreign_activity_before_accepting_a_successful_result() {
    for provider in ["claude", "agy"] {
        let f = Fixture::new(false).await;
        f.run(json!([fixture_step(provider, "work", "foreign")]))
            .await;
        let run = f.done().await;
        let a = &run["steps"][0]["attempts"][0];
        assert_eq!(run["status"], "failed", "{provider}");
        assert!(a["outputs"].is_null());
        assert!(a["error"].as_str().unwrap().contains("session"));
    }
}

#[tokio::test]
async fn expired_sign_in_blocks_only_the_selected_adapter_before_a_session_starts() {
    for (expired, other) in [("agy", "claude"), ("claude", "agy")] {
        let mut f = Fixture::new(false).await;
        drop(f._service);
        f._service = launch_configured(&f.state, None, true, |cmd| {
            cmd.env_clear()
                .env("PATH", "/usr/bin:/bin")
                .env("AGENT_GRAPH_TEST_PROVIDER", "1")
                .env("AGENT_GRAPH_TEST_SIGNED_OUT", expired);
        });
        let catalog = request(&f.state, json!({"op":"providers"})).await;
        let missing = &catalog[format!("scripted-{expired}")];
        assert_eq!(missing["installed"], true);
        assert_eq!(missing["signedIn"], false);
        assert_eq!(missing["models"], json!([]));
        assert!(missing["reason"].as_str().unwrap().contains("Sign in"));
        assert_eq!(catalog[format!("scripted-{other}")]["signedIn"], true);
        assert!(!catalog.to_string().contains("private@example.org"));
        f.run(json!([fixture_step(expired, "work", "write")])).await;
        let mut client = f.watch().await;
        loop {
            let frame = receive(&mut client).await;
            let run = &frame["runs"][0];
            if run["status"] == "running" {
                continue;
            }
            let a = &run["steps"][0]["attempts"][0];
            assert_eq!(run["status"], "paused");
            assert_eq!(a["recovery"]["category"], "authentication");
            assert!(a["session"].is_null());
            assert!(a["outputs"].is_null());
            assert!(a["error"].as_str().unwrap().contains("Sign in"));
            break;
        }
    }
}

#[tokio::test]
async fn only_an_explicit_continuation_uses_the_same_step_in_the_previous_iteration() {
    let f = Fixture::new(false).await;
    let mut implement = agent("implement", "Fix {{ loop.index }}");
    implement["agent"]["resume"] = json!("loop.previous");
    implement["next"] = json!([{"to":"independent"}]);
    let mut independent = agent("independent", "fresh");
    independent["next"] =
        json!([{"to":"stop","when":{"ref":"loop.index","equals":4}},{"to":"repair"}]);
    let empty = json!({"type":"object","properties":{}});
    let dispatch = json!({"id":"dispatch","result":{},"outputs":empty,
        "next":[{"to":"independent","when":{"ref":"loop.index","equals":3}},{"to":"implement"}]});
    let stop = json!({"id":"stop","result":{},"outputs":empty});
    f.run(json!([{"id":"repair","loop":{"maxIterations":4,"steps":[dispatch,implement,independent,stop]}}]))
        .await;
    let run = f.done().await;
    assert_eq!(run["status"], "succeeded", "{run}");
    let passes = &run["steps"][0]["iterations"];
    let id = |i: usize, s: usize| &passes[i]["steps"][s]["attempts"][0]["session"]["id"];
    assert!(id(0, 1).is_string());
    assert_eq!(id(0, 1), id(1, 1));
    assert_ne!(id(0, 2), id(1, 2));
    assert_ne!(id(0, 1), id(1, 2));
    assert!(id(2, 1).is_null());
    assert!(id(3, 1).is_string());
    assert_ne!(id(3, 1), id(1, 1));
}
#[path = "agents/writers.rs"]
mod writers;

#[tokio::test]
async fn default_workflow_contract_excludes_simulated_providers() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let schema = request(&state, json!({"op":"workflowSchema"})).await;
    assert_eq!(
        schema["$defs"]["step"]["properties"]["agent"]["properties"]["provider"]["enum"],
        json!(["codex", "claude", "agy"])
    );
}

#[tokio::test]
async fn configured_turn_budget_stops_before_the_next_provider_turn() {
    for provider in ["codex", "claude", "agy"] {
        let f = Fixture::new(false).await;
        let mut step = fixture_step(provider, "work", "write");
        step["agent"]["maxTurns"] = json!(1);
        step["agent"]["toolTimeoutSeconds"] = json!(10);
        step["agent"]["sessionTimeoutSeconds"] = json!(60);
        f.run(json!([step])).await;
        let run = f.done().await;
        assert!(
            run["steps"][0]["attempts"][0]["error"]
                .as_str()
                .is_some_and(|s| s.contains("turn limit")),
            "{run}"
        );
    }
}

#[tokio::test]
async fn cleanup_retires_only_owned_transcripts_and_keeps_session_evidence() {
    let f = Fixture::new(false).await;
    f.run(json!([agent(
        "edit",
        "shell: git commit --allow-empty -m tested"
    )]))
    .await;
    let run = f.done().await;
    assert_eq!(run["status"], "succeeded", "{run}");
    let ws = Path::new(run["workspace"]["path"].as_str().unwrap());
    let session = &run["steps"][0]["attempts"][0]["session"];
    let root = f.state.path().join("agent-graph/sessions");
    let history = root.join(session["history"].as_str().unwrap());
    fs::write(history.join("transcript"), "turn").unwrap();
    let unrelated = root.join("930eae6c-739e-4b64-9e46-44e10ff8a436");
    fs::create_dir(&unrelated).unwrap();
    let clean = json!({"op":"cleanWorkspace","id":run["id"]});
    assert!(request(&f.state, clean.clone()).await["error"].is_string());
    assert!(history.is_dir());
    git(f.repo.path(), &["fetch", ws.to_str().unwrap(), "HEAD"]);
    git(f.repo.path(), &["merge", "--ff-only", "FETCH_HEAD"]);
    let reply = request(&f.state, clean).await;
    assert_eq!(reply["run"]["workspace"]["cleaned"], true, "{reply}");
    assert!(!history.exists() && unrelated.is_dir());
    let frame = receive(&mut f.watch().await).await;
    assert_eq!(
        frame["runs"][0]["steps"][0]["attempts"][0]["session"],
        *session
    );
    assert!(
        frame["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "agentResult")
    );
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn transcripts_survive_while_retryable_or_recovered() {
    for case in ["failed", "cancelled", "recovered"] {
        let f = Fixture::new(false).await;
        let mut first = agent(
            "work",
            if case == "cancelled" {
                "question"
            } else {
                "fresh"
            },
        );
        let steps = if case == "failed" {
            first["next"] = json!([{"to":"fail"}]);
            json!([first, {"id":"fail","profile":"readOnly","command":{"argv":["sh","-ec","exit 1"]},
                "outputs":{"type":"object","properties":{}}}])
        } else {
            json!([first])
        };
        let started = f.run(steps).await;
        let id = &started["id"];
        if case == "cancelled" {
            f.until("reply").await;
            request(&f.state, json!({"op":"cancel","id":id})).await;
        }
        let run = f.done().await;
        if case == "recovered" {
            assert_eq!(run["status"], "succeeded");
            let reply = request(&f.state, json!({"op":"recoverWorkspace","id":id})).await;
            assert_eq!(reply["run"]["workspace"]["recovered"], true, "{reply}");
        } else {
            assert_eq!(run["status"], case, "{run}");
        }
        let history = f.state.path().join("agent-graph/sessions").join(
            run["steps"][0]["attempts"][0]["session"]["history"]
                .as_str()
                .unwrap(),
        );
        let ws = Path::new(run["workspace"]["path"].as_str().unwrap());
        fs::write(ws.join("draft"), "keep").unwrap();
        drop(f._service);
        let _restart = launch_at(
            &f.state,
            Some(run["finishedAt"].as_i64().unwrap() + 8 * 86_400_000),
        );
        let clean = json!({"op":"cleanWorkspace","id":id});
        assert!(request(&f.state, clean.clone()).await["error"].is_string());
        assert!(history.is_dir());
        fs::remove_file(ws.join("draft")).unwrap();
        let reply = request(&f.state, clean).await;
        assert_eq!(reply["run"]["workspace"]["cleaned"], true, "{reply}");
        assert_eq!(history.exists(), case == "recovered");
    }
}

#[tokio::test]
async fn installed_but_broken_clients_cannot_claim_readiness_or_expose_account_data() {
    let state = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let bin = home.path().join(".local/bin");
    std::fs::create_dir_all(&bin).unwrap();
    // Stand-ins fail every probe, including login checks. Never use the
    // developer's installation, account files, or subscription.
    for name in ["codex", "claude", "agy"] {
        std::fs::copy("/usr/bin/false", bin.join(name)).unwrap();
    }
    for (path, data) in [
        (
            ".claude/.credentials.json",
            json!({"claudeAiOauth":{"expiresAt":4102444800000_u64,"accessToken":"fixture-private"},"unrelated":"fixture-private"}),
        ),
        (
            ".gemini/antigravity-cli/antigravity-oauth-token",
            json!({"access_token":"fixture-private"}),
        ),
        (".codex/auth.json", json!({"auth":"fixture-private"})),
    ] {
        let file = home.path().join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, data.to_string()).unwrap();
    }
    let _service = launch_configured(&state, None, false, |cmd| {
        cmd.env_clear()
            .env("HOME", home.path())
            .env("PATH", "/usr/bin:/bin");
    });
    let reply = request(&state, json!({"op":"providers"})).await;
    assert!(!reply.to_string().contains("fixture-private"));
    for name in ["codex", "claude", "agy"] {
        assert_eq!(reply[name]["installed"], true, "{name}");
        assert_ne!(reply[name]["signedIn"], true, "{name}");
        assert_eq!(reply[name]["models"], json!([]), "{name}");
        assert_eq!(reply[name]["actions"], json!([]), "{name}");
        assert!(reply[name]["reason"].is_string(), "{name}");
    }
}
