mod common;
use common::{launch, request};
#[path = "common/bridge.rs"]
mod bridge;
use bridge::Client;
use serde_json::{Value, json};
use tempfile::TempDir;
#[tokio::test]
async fn discovery_is_scoped_and_revocation_applies_to_connected_clients() {
    let state = tempfile::tempdir().unwrap();
    let _service = launch(&state);
    let source = json!({"file":"review.workflow.json"});
    let client = Client::connect(&state, &source, false, "observe").await;
    let tools = client.0.list_all_tools().await.unwrap();
    assert!(tools.iter().any(|t| t.name == "capabilities"));
    let caps = client.call("capabilities", json!({})).await;
    assert_eq!(caps["source"]["file"], source["file"]);
    assert_eq!(caps["level"], "observe");
    assert_eq!(caps["author"], false);
    assert!(!caps.to_string().contains("token"));
    request(
        &state,
        json!({"op":"revoke","label":"observe","source":source}),
    )
    .await;
    assert!(
        client.call("capabilities", json!({})).await["error"]
            .as_str()
            .unwrap()
            .contains("revoked")
    );
    assert!(client.0.list_all_tools().await.is_err());
}

fn review() -> Value {
    serde_json::from_str(include_str!("../../examples/review.workflow.json")).unwrap()
}

#[tokio::test]
async fn author_round_trips_shared_prompts_layout_conditions_and_conflicts_in_both_scopes() {
    let state = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    assert!(
        std::process::Command::new("git")
            .args(["init", "-q"])
            .arg(project.path())
            .status()
            .unwrap()
            .success()
    );
    let _service = launch(&state);
    for (source, folder) in [
        (
            json!({"file":"review.workflow.json"}),
            state.path().join("agent-graph/workflows"),
        ),
        (
            json!({"file":"review.workflow.json","project":project.path()}),
            project.path().join(".agent-graph/workflows"),
        ),
    ] {
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("fix.md"), "Fix {{ inputs.issue }}").unwrap();
        let mut def = review();
        def["layout"] = json!({"zoom":0.7});
        def["steps"][2].as_object_mut().unwrap().remove("prompt");
        def["steps"][2]["promptFile"] = json!("fix.md");
        let creator = Client::connect(&state, &source, true, "none").await;
        let created = creator
            .call("saveWorkflow", json!({"source":source,"definition":def}))
            .await;
        assert_eq!(created["definition"], def, "{created}");
        // New imports retire prior credentials. The owner grants access to the new file.
        let author = Client::connect(&state, &source, true, "none").await;
        assert_eq!(
            author.call("workflowSchema", json!({})).await["title"],
            "Agent Graph Workflow"
        );
        let loaded = request(&state, json!({"op":"loadWorkflow","source":source})).await;
        assert_eq!(loaded, created);
        def["steps"][0]["position"] = json!({"x":82,"y":95});
        let moved = request(&state,json!({"op":"saveWorkflow","source":source,"revision":loaded["revision"],"definition":def})).await;
        let path = folder.join("review.workflow.json");
        def["name"] = json!("From disk");
        std::fs::write(&path, def.to_string()).unwrap();
        let stale = author
            .call(
                "saveWorkflow",
                json!({"source":source,"revision":moved["revision"],"definition":review()}),
            )
            .await;
        assert!(stale["error"].as_str().unwrap().contains("Reload"));
        let current = author.call("loadWorkflow", json!({"source":source})).await;
        assert_eq!(current["definition"], def);
        assert_eq!(current["files"]["fix.md"], "Fix {{ inputs.issue }}");
        def["steps"][0]["prompt"] = json!("Check this issue");
        let saved = author
            .call(
                "saveWorkflow",
                json!({"source":source,"revision":current["revision"],"definition":def}),
            )
            .await;
        assert_eq!(saved["definition"], def);
        assert_eq!(
            serde_json::from_slice::<Value>(&std::fs::read(&path).unwrap()).unwrap(),
            def
        );
        assert_eq!(
            request(&state, json!({"op":"loadWorkflow","source":source})).await,
            saved
        );
    }
}

async fn prepare(state: &TempDir, def: Value) -> Value {
    let source = json!({"file":"review.workflow.json"});
    let saved = request(
        state,
        json!({"op":"saveWorkflow","source":source,"definition":def}),
    )
    .await;
    assert!(saved["revision"].is_string(), "{saved}");
    source
}

fn start(source: &Value) -> Value {
    json!({"source":source,"inputs":{"issue":14,"approved":false}})
}

#[tokio::test]
async fn operate_and_observe_share_desktop_history_without_crossing_grants() {
    let state = tempfile::tempdir().unwrap();
    let _service = launch(&state);
    let mut def = review();
    def["steps"][0]["waitSeconds"] = json!(120);
    let source = prepare(&state, def).await;
    let author = Client::connect(&state, &source, true, "none").await;
    let observer = Client::connect(&state, &source, false, "observe").await;
    let operator = Client::connect(&state, &source, false, "operate").await;
    let watch = json!({"after":0});
    for client in [&author, &observer] {
        assert!(
            client.call("startWorkflow", start(&source)).await["error"]
                .as_str()
                .unwrap()
                .contains("Operate")
        );
        assert!(
            !client
                .0
                .list_all_tools()
                .await
                .unwrap()
                .iter()
                .any(|t| t.name == "startWorkflow")
        );
    }
    assert!(
        author.call("watch", watch.clone()).await["error"]
            .as_str()
            .unwrap()
            .contains("Observe")
    );
    assert!(
        operator
            .call("loadWorkflow", json!({"source":source}))
            .await["error"]
            .as_str()
            .unwrap()
            .contains("Authoring")
    );
    assert!(
        operator
            .call(
                "startWorkflow",
                start(&json!({"file":"other.workflow.json"}))
            )
            .await["error"]
            .as_str()
            .unwrap()
            .contains("No grant")
    );
    assert!(
        operator
            .call("startWorkflow", json!({"source":source,"inputs":{}}))
            .await["error"]
            .as_str()
            .unwrap()
            .contains("issue")
    );
    let started = operator.call("startWorkflow", start(&source)).await;
    let id = started["run"]["id"].as_i64().unwrap();
    assert_eq!(started["run"]["status"], "running");
    assert!(started["run"]["authorization"]["pending"].is_null());
    let first = observer.call("watch", watch.clone()).await;
    assert_eq!(first["runs"][0], started["run"]);
    assert_eq!(first["events"][0]["actor"], "agent:operate");
    let args = json!({"id":id});
    assert!(
        observer.call("cancel", args.clone()).await["error"]
            .as_str()
            .unwrap()
            .contains("Operate")
    );
    for (action, status) in [
        ("pause", "paused"),
        ("resume", "running"),
        ("cancel", "cancelled"),
        ("retry", "running"),
    ] {
        let result = operator.call(action, args.clone()).await;
        assert_eq!(result["run"]["status"], status, "{result}");
    }
    drop(operator);
    let desktop = request(&state, json!({"op":"watch","after":0})).await;
    assert_eq!(observer.call("watch", watch).await, desktop);
    assert_eq!(desktop["runs"][0]["steps"][0]["attempts"][1]["number"], 2);
    let delta = observer
        .call("watch", json!({"after":first["cursor"]}))
        .await;
    assert_eq!(delta["events"][0]["kind"], "paused");
    let unrelated = request(&state, json!({"op":"start","seconds":60})).await;
    let operator = Client::connect(&state, &source, false, "operate").await;
    assert!(
        operator
            .call("cancel", json!({"id":unrelated["run"]["id"]}))
            .await["error"]
            .is_string()
    );
    let scoped = observer
        .call("watch", json!({"after":delta["cursor"]}))
        .await;
    assert_eq!(scoped["runs"], desktop["runs"]);
    assert_eq!(scoped["events"], json!([]));
}

fn change(id: &Value) -> Value {
    json!({"id":id,"stepId":"review","attempt":1,"reason":"Independent evidence",
        "instructions":"Record the exception","outputs":{"ok":true},"branch":"fix"})
}

#[tokio::test]
async fn only_override_can_adjust_a_paused_attempt_within_the_frozen_graph() {
    let state = tempfile::tempdir().unwrap();
    let service = common::launch_at(&state, Some(1000));
    let source = prepare(&state, review()).await;
    request(
        &state,
        json!({"op":"setTrust","source":source,"trust":"trusted"}),
    )
    .await;
    let operator = Client::connect(&state, &source, false, "operate").await;
    let supervisor = Client::connect(&state, &source, false, "override").await;
    let started = operator.call("startWorkflow", start(&source)).await;
    let id = &started["run"]["id"];
    let args = json!({"id":id});
    let adjustment = change(id);
    let foreign = request(&state, json!({"op":"start","seconds":60})).await;
    for other in [&foreign["run"]["id"], &json!(99999)] {
        let refusal = supervisor.call("overrideStep", change(other)).await;
        assert_eq!(refusal["error"], "Override grant required for this Run");
    }
    assert!(
        supervisor.call("overrideStep", adjustment.clone()).await["error"]
            .as_str()
            .unwrap()
            .contains("Pause")
    );
    operator.call("pause", args.clone()).await;
    assert!(
        operator.call("overrideStep", adjustment.clone()).await["error"]
            .as_str()
            .unwrap()
            .contains("Override")
    );
    for (field, value) in [
        ("outputs", json!({"ok":2})),
        ("stepId", json!("fix")),
        ("branch", json!("review")),
        ("reason", json!(" ")),
        ("attempt", json!(2)),
    ] {
        let mut invalid = adjustment.clone();
        invalid[field] = value;
        assert!(
            supervisor.call("overrideStep", invalid).await["error"].is_string(),
            "{field}"
        );
    }
    let adjusted = supervisor.call("overrideStep", adjustment).await;
    assert_eq!(adjusted["run"]["status"], "paused", "{adjusted}");
    assert_eq!(adjusted["run"]["snapshot"], started["run"]["snapshot"]);
    drop(service);
    let _service = common::launch_at(&state, Some(4000));
    let finished = operator.call("resume", args).await;
    let run = &finished["run"];
    assert_eq!(run["status"], "succeeded", "{finished}");
    assert_eq!(run["steps"][0]["attempts"][0]["outputs"]["ok"], true);
    assert_eq!(
        run["steps"][0]["attempts"][0]["prompt"],
        "Record the exception"
    );
    assert_eq!(run["steps"][1]["attempts"], json!([]));
    assert_eq!(
        run["steps"][2]["attempts"][0]["outputs"]["message"],
        "Changes requested"
    );
    let frame = request(&state, json!({"op":"watch","after":0})).await;
    assert!(
        frame["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "overridden"
                && e["actor"] == "agent:override"
                && e["reason"] == "Independent evidence")
    );
}

#[tokio::test]
async fn combined_grants_cannot_remove_skip_or_satisfy_human_decisions() {
    let state = tempfile::tempdir().unwrap();
    let service = common::launch_at(&state, Some(1000));
    let mut def = review();
    def["steps"][2]["approval"] = json!("Review findings");
    def["steps"][2]["profile"] = json!("fullAccess");
    let source = prepare(&state, def).await;
    request(
        &state,
        json!({"op":"setTrust","source":source,"trust":"trusted"}),
    )
    .await;
    let agent = Client::connect(&state, &source, true, "override").await;
    let tools = agent.0.list_all_tools().await.unwrap();
    for name in [
        "grant",
        "access",
        "revoke",
        "setTrust",
        "reimport",
        "decide",
        "registerProject",
        "start",
        "startProject",
    ] {
        assert!(!tools.iter().any(|t| t.name == name));
        assert!(
            agent.call(name, json!({"source":source})).await["error"]
                .as_str()
                .unwrap()
                .contains("human")
        );
    }
    let loaded = agent.call("loadWorkflow", json!({"source":source})).await;
    let edit = json!({"source":source,"revision":loaded["revision"],"definition":review()});
    assert!(
        agent.call("saveWorkflow", edit.clone()).await["error"]
            .as_str()
            .unwrap()
            .contains("Gate")
    );
    let started = agent.call("startWorkflow", start(&source)).await;
    let id = &started["run"]["id"];
    let args = json!({"id":id});
    agent.call("pause", args.clone()).await;
    assert!(
        agent.call("overrideStep", change(id)).await["error"]
            .as_str()
            .unwrap()
            .contains("protected")
    );
    agent.call("resume", args.clone()).await;
    drop(service);
    let _service = common::launch_at(&state, Some(4000));
    let frame = agent.call("watch", json!({"after":0})).await;
    let pending = &frame["runs"][0]["authorization"]["pending"];
    assert_eq!(pending["kind"], "gate");
    let approve =
        json!({"op":"decide","id":id,"decision":pending["id"],"approve":true,"reason":"Spoof"});
    for tool in ["decide", "resume", "overrideStep", "capabilities"] {
        assert!(agent.call(tool, approve.clone()).await["error"].is_string());
    }
    assert!(
        agent.call("resume", args.clone()).await["error"]
            .as_str()
            .unwrap()
            .contains("Human")
    );
    agent.call("cancel", args.clone()).await;
    let retried = agent.call("retry", args.clone()).await;
    let gate = &retried["run"]["authorization"]["pending"];
    assert_eq!(gate["kind"], "gate");
    assert_ne!(gate["id"], pending["id"]);
    let approved = request(
        &state,
        json!({"op":"decide","id":id,"decision":gate["id"],"approve":true,"reason":"Reviewed"}),
    )
    .await;
    assert_eq!(
        approved["run"]["authorization"]["pending"]["kind"],
        "fullAccess"
    );
    assert!(
        agent.call("overrideStep", change(id)).await["error"]
            .as_str()
            .unwrap()
            .contains("Human")
    );
    assert!(agent.call("resume", args).await["error"].is_string());
    request(
        &state,
        json!({"op":"setTrust","source":source,"trust":"onChange"}),
    )
    .await;
    assert!(
        agent.call("saveWorkflow", edit).await["error"]
            .as_str()
            .unwrap()
            .contains("Gate")
    );
    let unchanged = agent.call("loadWorkflow", json!({"source":source})).await;
    assert_eq!(unchanged["revision"], loaded["revision"]);
}

#[tokio::test]
async fn validation_requires_authoring_and_identifies_bad_references_without_writing() {
    let state = tempfile::tempdir().unwrap();
    let _service = launch(&state);
    let source = prepare(&state, review()).await;
    let author = Client::connect(&state, &source, true, "none").await;
    let observer = Client::connect(&state, &source, false, "override").await;
    let mut args = json!({"source":source,"definition":review()});
    assert_eq!(
        author.call("validateWorkflow", args.clone()).await["valid"],
        true
    );
    assert!(
        observer.call("validateWorkflow", args.clone()).await["error"]
            .as_str()
            .unwrap()
            .contains("Authoring")
    );
    args["definition"]["steps"][2]["prompt"] = json!("Read {{ steps.missing.outputs.message }}");
    let bad = author.call("validateWorkflow", args).await;
    let error = bad["error"].as_str().unwrap();
    assert!(
        error.contains("fix") && error.contains("missing"),
        "{error}"
    );
    assert_eq!(
        author.call("loadWorkflow", json!({"source":source})).await["definition"],
        review()
    );
}

#[tokio::test]
async fn a_planted_bridge_credential_cannot_leak_through_files_errors_or_interventions() {
    let state = tempfile::tempdir().unwrap();
    let _service = launch(&state);
    let source = prepare(&state, review()).await;
    let grant = request(
        &state,
        json!({"op":"grant","source":source,"label":"Owner","author":true,"level":"override"}),
    )
    .await;
    let token = grant["token"].as_str().unwrap();
    let client = Client::with_token(&state, token).await;
    let mut def = review();
    def["description"] = json!(token);
    std::fs::write(
        state
            .path()
            .join("agent-graph/workflows/review.workflow.json"),
        def.to_string(),
    )
    .unwrap();
    let result = client.call("loadWorkflow", json!({"source":source})).await;
    assert!(!result.to_string().contains(token));
    assert!(result["error"].is_string());
    let mut args = start(&source);
    args["inputs"]["issue"] = json!(token);
    let error = client.call("startWorkflow", args).await;
    assert!(!error.to_string().contains(token));
    let mut args = change(&json!(1));
    args["instructions"] = json!(token);
    let error = client.call("overrideStep", args).await;
    assert!(error["error"].as_str().unwrap().contains("credential"));
}

#[tokio::test]
async fn loop_extension_follows_service_support_and_requires_override() {
    let state = tempfile::tempdir().unwrap();
    let _service = launch(&state);
    let source = json!({"file":"review.workflow.json"});
    let inspector = Client::connect(&state, &source, false, "override").await;
    let tools = inspector.0.list_all_tools().await.unwrap();
    let supports_loops =
        inspector.call("workflowSchema", json!({})).await["$defs"]["loop"].is_object();
    assert_eq!(
        tools.iter().any(|tool| tool.name == "extendLoop"),
        supports_loops
    );
    if !supports_loops {
        return;
    }
    let schema = json!({"type":"object","properties":{"n":{"type":"integer"}},"required":["n"]});
    let body = json!([
        {"id":"tick","result":{"n":"{{ loop.index }}"},"outputs":schema,
         "next":[{"to":"stop","when":{"ref":"loop.index","equals":6}},{"to":"work"}]},
        {"id":"stop","result":{"n":"{{ inputs.n }}"},"outputs":schema}
    ]);
    let def = json!({"name":"Review","version":1,"inputs":schema,"steps":[{"id":"work","loop":{"steps":body}}]});
    prepare(&state, def).await;
    request(
        &state,
        json!({"op":"setTrust","source":source,"trust":"trusted"}),
    )
    .await;
    let operator = Client::connect(&state, &source, false, "operate").await;
    let agent = Client::connect(&state, &source, false, "override").await;
    let start = operator
        .call("startWorkflow", json!({"source":source,"inputs":{"n":7}}))
        .await;
    let run = &start["run"];
    assert_eq!(run["loopPause"]["limit"], 5, "{start}");
    let args = json!({"id":run["id"],"decision":run["loopPause"]["id"],"additional":1,"reason":"One more pass"});
    assert!(
        operator.call("extendLoop", args.clone()).await["error"]
            .as_str()
            .unwrap()
            .contains("Override")
    );
    let result = agent.call("extendLoop", args.clone()).await;
    assert_eq!(result["run"]["status"], "succeeded", "{result}");
    assert_eq!(result["run"]["snapshot"], run["snapshot"]);
    assert_eq!(
        result["run"]["steps"][0]["iterations"]
            .as_array()
            .unwrap()
            .len(),
        6
    );
    assert!(agent.call("extendLoop", args).await["error"].is_string());
}

#[tokio::test]
async fn credential_literals_in_prompts_and_activity_stay_private() {
    let state = tempfile::tempdir().unwrap();
    let _service = launch(&state);
    let source = prepare(&state, review()).await;
    let agent = Client::connect(&state, &source, true, "override").await;
    let secret = "ghp_examplePrivateValueForTestOnly";
    let mut ordinary = review();
    ordinary["steps"][2]["prompt"] = json!("Fix risk-assessment export in disk-usage-report");
    let valid = agent
        .call(
            "validateWorkflow",
            json!({"source":source,"definition":ordinary}),
        )
        .await;
    assert!(valid.get("error").is_none(), "{valid}");
    ordinary["steps"][2]["prompt"] = json!("test sk-examplePrivateValueForTestOnly");
    let blocked = agent
        .call(
            "validateWorkflow",
            json!({"source":source,"definition":ordinary}),
        )
        .await;
    assert!(blocked["error"].as_str().unwrap().contains("credential"));
    let mut def = review();
    def["steps"][2]["prompt"] = json!(format!("Bearer {secret}"));
    let path = state
        .path()
        .join("agent-graph/workflows/review.workflow.json");
    std::fs::write(&path, def.to_string()).unwrap();
    let result = agent.call("loadWorkflow", json!({"source":source})).await;
    assert!(!result.to_string().contains(secret));
    assert!(result["error"].is_string());
    std::fs::write(path, review().to_string()).unwrap();
    request(
        &state,
        json!({"op":"setTrust","source":source,"trust":"trusted"}),
    )
    .await;
    let started = agent.call("startWorkflow", start(&source)).await;
    let id = &started["run"]["id"];
    agent.call("pause", json!({"id":id})).await;
    let mut args = change(id);
    args["reason"] = json!(format!("api_key={secret}"));
    assert!(agent.call("overrideStep", args).await["error"].is_string());
    let frame = request(&state, json!({"op":"watch","after":0})).await;
    assert!(!frame.to_string().contains(secret));
}

#[tokio::test]
async fn named_agent_events_map_into_the_same_group_and_history_is_scoped() {
    let state = tempfile::tempdir().unwrap();
    let _service = launch(&state);
    let source = json!({"file":"tickets.workflow.json"});
    let def = json!({"name":"Triage","version":1,"inputs":{"type":"object","properties":{"issue":{"type":"integer"}},"required":["issue"]},
        "triggers":[{"id":"bot","kind":"agent","filter":{"kind":"issue"},"inputs":{"issue":"{{event.number}}"}},{"id":"human","kind":"manual","inputs":{"issue":"{{event.ticket}}"}}],
        "overlap":{"policy":"skip","groupBy":["issue"]},
        "steps":[{"id":"work","waitSeconds":120,"outputs":{"type":"object","properties":{}},"result":{}}]});
    let saved = request(
        &state,
        json!({"op":"saveWorkflow","source":source,"definition":def}),
    )
    .await;
    assert!(saved["revision"].is_string(), "{saved}");
    let agent = Client::connect(&state, &source, true, "operate").await;
    let caller = json!({"source":source,"trigger":"bot","inputs":{"kind":"issue","number":5}});
    let started = agent.call("startWorkflow", caller.clone()).await;
    assert_eq!(started["run"]["status"], "running", "{started}");
    assert_eq!(started["run"]["snapshot"]["inputs"]["issue"], 5);
    let manual = request(
        &state,
        json!({"op":"startWorkflow","source":source,"trigger":"human","inputs":{"ticket":5}}),
    )
    .await;
    assert_eq!(manual["request"]["status"], "skipped", "{manual}");
    for invalid in [
        json!({"trigger":"human","source":source,"inputs":{"ticket":7}}),
        json!({"trigger":"bot","source":source,"inputs":{"kind":"issue","number":"7"}}),
    ] {
        assert!(agent.call("startWorkflow", invalid).await["error"].is_string());
    }
    let observer = Client::connect(&state, &source, false, "observe").await;
    assert!(observer.call("startWorkflow", caller).await["error"].is_string());
    let frame = observer.call("watch", json!({"after":0})).await;
    assert!(
        frame["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["request"]["trigger"] == "bot" && e["request"]["status"] == "started")
    );
    assert!(
        frame["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["request"]["status"] == "skipped")
    );
    let other = Client::connect(
        &state,
        &json!({"file":"other.workflow.json"}),
        false,
        "observe",
    )
    .await;
    assert_eq!(
        other.call("watch", json!({"after":0})).await["events"],
        json!([])
    );
}

#[tokio::test]
async fn queued_agent_request_cannot_use_a_reissued_operate_grant() {
    let state = tempfile::tempdir().unwrap();
    let _service = launch(&state);
    let source = prepare(
        &state,
        json!({
            "version":1,"name":"Triage","inputs":{"type":"object","properties":{}},
            "triggers":[{"kind":"agent","id":"bot","inputs":{}}],
            "overlap":{"policy":"queue"},
            "steps":[{"id":"work","result":{},"outputs":{"type":"object","properties":{}}}]
        }),
    )
    .await;
    let first = request(
        &state,
        json!({"op":"startWorkflow","source":source,"inputs":{}}),
    )
    .await;
    assert_eq!(first["run"]["status"], "paused");
    let agent = Client::connect(&state, &source, false, "operate").await;
    let queued = agent
        .call(
            "startWorkflow",
            json!({"source":source,"trigger":"bot","inputs":{}}),
        )
        .await;
    assert_eq!(queued["request"]["status"], "queued", "{queued}");
    let _replacement = Client::connect(&state, &source, false, "operate").await;
    request(&state, json!({"op":"cancel","id":first["run"]["id"]})).await;
    let mut stream = common::connect(&state, json!({"op":"watch","after":0})).await;
    loop {
        let frame = common::receive(&mut stream).await;
        if let Some(event) = frame["events"].as_array().unwrap().iter().find(|e| {
            e["request"]["id"] == queued["request"]["id"]
                && matches!(e["request"]["status"].as_str(), Some("failed" | "started"))
        }) {
            assert_eq!(event["request"]["status"], "failed", "{event}");
            assert!(
                event["request"]["reason"]
                    .as_str()
                    .unwrap()
                    .contains("revoked")
            );
            assert_eq!(frame["runs"].as_array().unwrap().len(), 1);
            break;
        }
    }
}

#[tokio::test]
async fn observe_lists_only_the_granted_project_and_inspects_only_its_runs() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let mut repos = vec![];
    for _ in 0..2 {
        let repo = tempfile::Builder::new()
            .prefix("task-scheduler")
            .tempdir()
            .unwrap();
        common::git(repo.path(), &["init", "-b", "main", "--template="]);
        common::git(repo.path(), &["commit", "--allow-empty", "-m", "seed"]);
        request(&state, json!({"op":"registerProject","path":repo.path()})).await;
        repos.push(repo);
    }
    let source = json!({"project":repos[0].path(),"file":"review.workflow.json"});
    request(
        &state,
        json!({"op":"saveWorkflow","source":source,"definition":review()}),
    )
    .await;
    let agent = Client::connect(&state, &source, false, "observe").await;
    let projects = agent.call("projects", json!({})).await;
    assert_eq!(
        projects["projects"].as_array().map(Vec::len),
        Some(1),
        "{projects}"
    );
    let started = request(
        &state,
        json!({"op":"startWorkflow","source":source,"inputs":{"issue":14,"approved":false}}),
    )
    .await;
    let args = json!({"id":started["run"]["id"]});
    let info = agent.call("inspectWorkspace", args.clone()).await;
    assert_eq!(info["blocked"], "Run still active", "{info}");
    assert!(agent.call("cleanWorkspace", args.clone()).await["error"].is_string());
    assert!(agent.call("inspectWorkspace", json!({"id":999})).await["error"].is_string());
    let local = Client::spawn(&state, None).await;
    let run = local.call("startWorkflow", start(&source)).await;
    assert_eq!(run["run"]["status"], "running", "{run}");
    assert_eq!(run["run"]["workspace"]["mode"], "isolated");
    assert!(local.call("inspectWorkspace", args).await["error"].is_string());
}

#[tokio::test]
async fn an_inline_loop_round_trips_through_load_validate_and_save() {
    let state = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let _service = launch(&state);
    // The example is one file. No other Workflow is present.
    let def: Value =
        serde_json::from_str(include_str!("../../examples/repair-loop.workflow.json")).unwrap();
    let source = json!({"file":"repair-loop.workflow.json","project":project.path()});
    let creator = Client::connect(&state, &source, true, "none").await;
    let created = creator
        .call("saveWorkflow", json!({"source":source,"definition":def}))
        .await;
    assert_eq!(created["definition"], def, "{created}");
    let folder = project.path().join(".agent-graph/workflows");
    let files: Vec<_> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(files, ["repair-loop.workflow.json"]);
    let author = Client::connect(&state, &source, true, "none").await;
    let loaded = author.call("loadWorkflow", json!({"source":source})).await;
    assert_eq!(loaded["definition"], def);
    assert_eq!(
        loaded["definition"]["steps"][0]["loop"]["steps"][5]["id"],
        "review"
    );
    let args = json!({"source":source,"definition":loaded["definition"]});
    assert_eq!(author.call("validateWorkflow", args).await["valid"], true);
    let saved = author
        .call(
            "saveWorkflow",
            json!({"source":source,"revision":loaded["revision"],"definition":loaded["definition"]}),
        )
        .await;
    assert_eq!(saved["definition"], def);
    assert_eq!(saved["revision"], loaded["revision"]);
    let mut crossing = def.clone();
    crossing["steps"][0]["loop"]["steps"][0]["next"][0]["to"] = json!("ready");
    let bad = author
        .call(
            "validateWorkflow",
            json!({"source":source,"definition":crossing}),
        )
        .await;
    assert!(
        bad["error"].as_str().is_some_and(
            |e| e.contains("Step implement.next[0].to: ready is outside Loop repairLoop")
        ),
        "{bad}"
    );
}

#[tokio::test]
async fn local_bridge_starts_without_a_grant_but_cannot_control_or_edit() {
    let state = tempfile::tempdir().unwrap();
    let _service = launch(&state);
    let mut def = review();
    def["steps"][0]["waitSeconds"] = json!(120);
    let source = prepare(&state, def).await;
    let client = Client::spawn(&state, None).await;
    let caps = client.call("capabilities", json!({})).await;
    assert_eq!(caps["localStart"], true);
    assert_eq!(caps["level"], "none");
    let tools = client.0.list_all_tools().await.unwrap();
    assert_eq!(tools.len(), 4);
    assert!(tools.iter().any(|t| t.name == "startWorkflow"));
    for (name, args) in [
        ("watch", json!({"after":0})),
        ("loadWorkflow", json!({"source":source})),
        ("cancel", json!({"id":1})),
        ("startWorkflow", json!({"source":source,"inputs":{}})),
        (
            "startWorkflow",
            json!({"source":source,"revision":"stale","inputs":{"issue":1,"approved":true}}),
        ),
    ] {
        assert!(client.call(name, args).await["error"].is_string(), "{name}");
    }
    let started = client.call("startWorkflow", start(&source)).await;
    assert_eq!(started["run"]["status"], "running", "{started}");
    assert!(started["run"]["authorization"]["pending"].is_null());
    let desktop = request(&state, json!({"op":"watch","after":0})).await;
    assert_eq!(desktop["events"][0]["actor"], "local agent");
    let mut manual = start(&source);
    manual["op"] = json!("startWorkflow");
    let other = request(&state, manual).await;
    assert_eq!(other["run"]["authorization"]["pending"]["kind"], "start");
    let bad = Client::with_token(&state, &"a".repeat(64)).await;
    assert!(
        bad.call("startWorkflow", start(&source)).await["error"]
            .as_str()
            .unwrap()
            .contains("revoked")
    );
}

#[tokio::test]
async fn local_agent_trigger_keeps_its_identity_across_queue_and_restart() {
    let state = tempfile::tempdir().unwrap();
    let service = launch(&state);
    let source = prepare(&state, json!({
        "version":1,"name":"Triage","inputs":{"type":"object","properties":{}},
        "triggers":[{"kind":"agent","id":"bot","inputs":{}},{"kind":"manual","id":"person","inputs":{}}],
        "overlap":{"policy":"queue"},
        "steps":[{"id":"work","result":{},"outputs":{"type":"object","properties":{}}}]
    })).await;
    let first = request(
        &state,
        json!({"op":"startWorkflow","source":source,"inputs":{}}),
    )
    .await;
    let client = Client::spawn(&state, None).await;
    let call = |id: &str| json!({"source":source,"trigger":id,"inputs":{}});
    assert!(client.call("startWorkflow", call("person")).await["error"].is_string());
    let queued = client.call("startWorkflow", call("bot")).await;
    assert_eq!(queued["request"]["status"], "queued", "{queued}");
    assert_eq!(queued["request"]["sourceKind"], "agent");
    drop(service);
    let _service = launch(&state);
    request(&state, json!({"op":"cancel","id":first["run"]["id"]})).await;
    let mut stream = common::connect(&state, json!({"op":"watch","after":0})).await;
    loop {
        let frame = common::receive(&mut stream).await;
        if frame["runs"].as_array().unwrap().len() == 2 {
            assert_eq!(frame["runs"][0]["status"], "succeeded", "{frame}");
            assert!(
                frame["events"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|e| e["runId"] == 2 && e["actor"] == "local agent")
            );
            break;
        }
    }
}

#[tokio::test]
async fn competing_editors_preserve_the_running_route_and_watch_agrees_after_restart() {
    let state = TempDir::new().unwrap();
    let repo = TempDir::new().unwrap();
    common::git(&repo, &["init", "-b", "main", "--template="]);
    common::git(&repo, &["commit", "--allow-empty", "-m", "base"]);
    let source = json!({"project":repo.path(),"file":"review.workflow.json"});
    let service = common::launch_at(&state, Some(1000));
    let saved = request(
        &state,
        json!({"op":"saveWorkflow","source":source,"definition":review()}),
    )
    .await;
    let client = Client::connect(&state, &source, true, "operate").await;
    let old = client.call("startWorkflow", start(&source)).await;
    assert_eq!(old["run"]["status"], "running", "{old}");

    // Both editors start from the same revision and reverse the condition.
    // Only one can save. Each leaves a different label for its result.
    let edit = |label: &str| {
        let mut def = review();
        def["steps"][0]["next"][0]["when"]["equals"] = json!(false);
        def["steps"][1]["result"]["message"] = json!(label);
        json!({"source":source,"revision":saved["revision"],"definition":def})
    };
    let mut desktop = edit("desktop");
    desktop["op"] = json!("saveWorkflow");
    let (a, b) = tokio::join!(
        request(&state, desktop),
        client.call("saveWorkflow", edit("MCP"))
    );
    let (won, lost) = if a["revision"].is_string() {
        (a, b)
    } else {
        (b, a)
    };
    assert!(lost["error"].as_str().unwrap().contains("Reload"), "{lost}");
    let loaded = client.call("loadWorkflow", json!({"source":source})).await;
    assert_eq!(loaded, won);
    let file = repo
        .path()
        .join(".agent-graph/workflows/review.workflow.json");
    let bytes = std::fs::read(&file).unwrap();
    let mut invalid = won["definition"].clone();
    invalid["steps"][0]["subworkflow"] =
        json!({"file":"retired.workflow.json","scope":"global","inputs":{}});
    let refused = client
        .call(
            "saveWorkflow",
            json!({"source":source,"revision":won["revision"],"definition":invalid}),
        )
        .await;
    assert!(
        refused["error"]
            .as_str()
            .unwrap()
            .contains("cannot call another Workflow"),
        "{refused}"
    );
    assert_eq!(std::fs::read(file).unwrap(), bytes);
    let fresh = client.call("startWorkflow", start(&source)).await;
    assert_eq!(fresh["run"]["status"], "running", "{fresh}");
    assert_ne!(old["run"]["snapshot"], fresh["run"]["snapshot"]);
    drop(service);
    let _restart = common::launch_at(&state, Some(4000));
    let mut watch = common::connect(&state, json!({"op":"watch","after":0})).await;
    loop {
        let frame = common::receive(&mut watch).await;
        if frame["runs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["status"] == "running")
        {
            continue;
        }
        break;
    }
    let frame = request(&state, json!({"op":"watch","after":0})).await;
    assert_eq!(client.call("watch", json!({"after":0})).await, frame);
    for (started, to, chosen, skipped, message) in [
        (old, "fix", 2, 1, json!("Changes requested")),
        (
            fresh,
            "ready",
            1,
            2,
            won["definition"]["steps"][1]["result"]["message"].clone(),
        ),
    ] {
        let id = &started["run"]["id"];
        let run = frame["runs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == *id)
            .unwrap();
        assert_eq!(run["status"], "succeeded");
        assert_eq!(run["snapshot"], started["run"]["snapshot"]);
        let steps = &run["steps"];
        assert_eq!(steps[0]["attempts"].as_array().unwrap().len(), 1);
        assert_eq!(steps[0]["attempts"][0]["outputs"]["ok"], false);
        assert_eq!(steps[chosen]["attempts"][0]["outputs"]["message"], message);
        assert_eq!(steps[skipped]["attempts"], json!([]));
        let routes: Vec<_> = frame["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["runId"] == *id && e["kind"] == "routed")
            .map(|e| &e["to"])
            .collect();
        assert_eq!(routes, [to]);
    }
}
