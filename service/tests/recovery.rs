mod common;
use common::*;
use serde_json::{Value, json};
use tempfile::TempDir;

fn workflow(steps: Value) -> Value {
    json!({"version":1,"name":"Recovery","inputs":{"type":"object","properties":{}},"steps":steps})
}
async fn start(state: &TempDir, steps: Value) -> Value {
    let source = json!({"file":"recovery.workflow.json"});
    let save = request(
        state,
        json!({"op":"saveWorkflow","source":source,"definition":workflow(steps)}),
    )
    .await;
    assert!(save["revision"].is_string(), "{save}");
    let reply = request(
        state,
        json!({"op":"startWorkflow","source":source,"inputs":{}}),
    )
    .await;
    approve(state, &reply["run"]).await
}

async fn frame(state: &TempDir) -> Value {
    request(state, json!({"op":"watch","after":0})).await
}

#[tokio::test]
async fn gated_correction_survives_crash_and_preserves_completed_attempts() {
    let state = TempDir::new().unwrap();
    let service = launch_at(&state, Some(1000));
    let run=start(&state,json!([
        {"id":"base","result":{"sha":"abc"},"outputs":{"type":"object","properties":{"sha":{"type":"string"}},"required":["sha"]},"next":[{"to":"review"}]},
        {"id":"review","approval":"Review this commit","prompt":"Review {{ steps.base.outputs.sha }}","result":{},
         "outputs":{"type":"object","properties":{"valid":{"type":"boolean"}},"required":["valid"]},
         "recovery":{"invalidOutput":{"maxRetries":1,"delaySeconds":4,"fallback":"stop"}}},
        {"id":"stop","result":{},"outputs":{"type":"object","properties":{}}}
    ])).await;
    assert_eq!(run["authorization"]["pending"]["kind"], "gate");
    drop(service);
    let service = launch_at(&state, Some(2000));
    assert_eq!(frame(&state).await["runs"][0], run);
    let waiting = approve(&state, &run).await;
    assert_eq!(waiting["status"], "running", "{waiting}");
    assert_eq!(
        waiting["steps"][1]["attempts"][0]["recovery"]["retryAt"],
        6000
    );
    drop(service);
    let service = launch_at(&state, Some(5999));
    assert_eq!(frame(&state).await["runs"][0], waiting);
    drop(service);
    let _service = launch_at(&state, Some(6000));
    let next = frame(&state).await;
    let gated = &next["runs"][0];
    assert_eq!(gated["authorization"]["pending"]["kind"], "gate");
    assert_ne!(
        gated["authorization"]["pending"]["id"],
        run["authorization"]["pending"]["id"]
    );
    let done = approve(&state, gated).await;
    assert_eq!(done["status"], "succeeded", "{done}");
    assert_eq!(done["snapshot"], run["snapshot"]);
    assert_eq!(done["steps"][0], run["steps"][0]);
    let attempts = &done["steps"][1]["attempts"];
    assert_eq!(attempts[0], waiting["steps"][1]["attempts"][0]);
    assert_eq!(attempts[1]["number"], 2);
    assert!(attempts[1]["prompt"].as_str().unwrap().contains("valid"));
    assert_eq!(attempts[1]["recovery"]["fallback"], "stop");
    assert_eq!(done["steps"][2]["attempts"][0]["status"], "succeeded");
    assert!(
        next["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "retryScheduled" && e["recovery"]["retryAt"] == 6000)
    );
}

// Stand in for a provider outside the coordinator. Holding a request open
// gives us an explicit crash point, without a race against service timers.
struct Remote {
    socket: tokio::net::UnixListener,
    state: TempDir,
}
impl Remote {
    fn new() -> Self {
        let state = TempDir::new().unwrap();
        let socket = tokio::net::UnixListener::bind(state.path().join("remote")).unwrap();
        Self { socket, state }
    }
    fn launch(&self, at: i64, kind: &str) -> Service {
        launch_configured(&self.state, Some(at), true, |cmd| {
            cmd.env("AGENT_GRAPH_TEST_ADAPTER", self.state.path().join("remote"))
                .env("AGENT_GRAPH_TEST_KIND", kind);
        })
    }
    async fn receive(&self) -> (Value, tokio::net::UnixStream) {
        use tokio::io::{AsyncBufReadExt, BufReader};
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            let (mut stream, _) = self.socket.accept().await.unwrap();
            let mut line = String::new();
            BufReader::new(&mut stream)
                .read_line(&mut line)
                .await
                .unwrap();
            (serde_json::from_str(&line).unwrap(), stream)
        })
        .await
        .expect("no external request")
    }
    async fn reply(&self, action: &str, result: Value) -> Value {
        use tokio::io::AsyncWriteExt;
        let (req, mut stream) = self.receive().await;
        assert_eq!(req["action"], action, "{req}");
        stream
            .write_all(result.to_string().as_bytes())
            .await
            .unwrap();
        req
    }
    async fn until(&self, kind: &str) -> Value {
        self.until_attempt(kind, None).await
    }
    async fn until_attempt(&self, kind: &str, attempt: Option<usize>) -> Value {
        let mut client = connect(&self.state, json!({"op":"watch","after":0})).await;
        loop {
            let msg = receive(&mut client).await;
            if msg["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["kind"] == kind && attempt.is_none_or(|n| e["attempt"] == n))
            {
                return msg["runs"][0].clone();
            }
        }
    }
}
fn remote_step() -> Value {
    json!({"id":"external","prompt":"Get review","result":{},"outputs":{"type":"object","properties":{"id":{"type":"integer"}},"required":["id"]}})
}
#[tokio::test]
async fn safe_network_backoff_and_rate_limit_reset_survive_pause_and_reboot() {
    let fixture = Remote::new();
    let service = fixture.launch(10000, "read");
    let mut step = remote_step();
    step["recovery"] =
        json!({"network":{"maxRetries":2,"delaySeconds":3},"rateLimit":{"maxRetries":1}});
    start(&fixture.state, json!([step])).await;
    fixture.reply("execute", json!({"failure":"network"})).await;
    let first = fixture.until("retryScheduled").await;
    assert_eq!(first["retryAt"], 13000);
    drop(service);
    let service = fixture.launch(13000, "read");
    fixture.reply("execute", json!({"failure":"network"})).await;
    let second = fixture.until_attempt("retryScheduled", Some(2)).await;
    assert_eq!(second["retryAt"], 19000);
    request(&fixture.state, json!({"op":"pause","id":1})).await;
    drop(service);
    let service = fixture.launch(20000, "read");
    let msg = frame(&fixture.state).await;
    assert_eq!(
        msg["runs"][0]["steps"][0]["attempts"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    request(&fixture.state, json!({"op":"resume","id":1})).await;
    fixture
        .reply("execute", json!({"failure":"rateLimit","resetAt":45000}))
        .await;
    let limited = fixture.until_attempt("retryScheduled", Some(3)).await;
    assert_eq!(limited["retryAt"], 45000);
    drop(service);
    let _service = fixture.launch(45000, "read");
    fixture.reply("execute", json!({"outputs":{"id":43}})).await;
    let done = fixture.until("succeeded").await;
    assert_eq!(done["steps"][0]["attempts"][3]["outputs"]["id"], 43);
}

#[tokio::test]
async fn expired_login_pauses_until_human_resume_and_malformed_result_requests_correction() {
    let fixture = Remote::new();
    let service = fixture.launch(1000, "read");
    let step = remote_step();
    start(&fixture.state, json!([step])).await;
    fixture
        .reply("execute", json!({"failure":"authentication"}))
        .await;
    let stopped = fixture.until("interventionRequired").await;
    assert_eq!(stopped["status"], "paused");
    assert_eq!(
        stopped["steps"][0]["attempts"][0]["recovery"]["category"],
        "authentication"
    );
    drop(service);
    let service = fixture.launch(5000, "read");
    assert_eq!(frame(&fixture.state).await["runs"][0], stopped);
    request(&fixture.state, json!({"op":"resume","id":1})).await;
    fixture
        .reply("execute", json!({"outputs":{"verdict":true}}))
        .await;
    let delayed = fixture.until("retryScheduled").await;
    assert_eq!(
        delayed["steps"][0]["attempts"][1]["recovery"]["category"],
        "invalidOutput"
    );
    drop(service);
    let _service = fixture.launch(6000, "read");
    let request = fixture.reply("execute", json!({"outputs":{"id":44}})).await;
    assert!(request["prompt"].as_str().unwrap().contains("Correct"));
    let done = fixture.until("succeeded").await;
    assert_eq!(done["steps"][0]["attempts"][2]["outputs"]["id"], 44);
}

#[tokio::test]
async fn lost_write_response_reuses_confirmed_result_even_after_second_crash() {
    let fixture = Remote::new();
    let service = fixture.launch(1000, "write");
    let run=start(&fixture.state,json!([
        {"id":"base","result":{"head":"abc"},"outputs":{"type":"object","properties":{"head":{"type":"string"}}},"next":[{"to":"external"}]},
        remote_step()
    ])).await;
    let mut effects = vec![];
    let (write, _lost) = fixture.receive().await;
    assert_eq!(write["action"], "execute");
    effects.push((write["key"].clone(), 123));
    drop(service);
    let service = fixture.launch(2000, "write");
    let (check, _lost_again) = fixture.receive().await;
    assert_eq!(check["action"], "verify");
    assert_eq!(check["key"], write["key"]);
    drop(service);
    let _service = fixture.launch(3000, "write");
    let (check, mut stream) = fixture.receive().await;
    if check["action"] == "execute" {
        effects.push((check["key"].clone(), 124));
    }
    let found = effects
        .iter()
        .find(|(key, _)| key == &check["key"])
        .unwrap();
    use tokio::io::AsyncWriteExt;
    stream
        .write_all(json!({"outputs":{"id":found.1}}).to_string().as_bytes())
        .await
        .unwrap();
    drop(stream);
    let done = fixture.until("succeeded").await;
    assert_eq!(effects.len(), 1);
    assert_eq!(done["steps"][0], run["steps"][0]);
    assert_eq!(done["steps"][1]["attempts"].as_array().unwrap().len(), 1);
    assert_eq!(done["steps"][1]["attempts"][0]["outputs"]["id"], 123);
    let msg = frame(&fixture.state).await;
    assert!(
        msg["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "writeConfirmed")
    );
}

#[tokio::test]
async fn only_confirmed_absence_allows_a_new_write_attempt() {
    let fixture = Remote::new();
    let service = fixture.launch(1000, "write");
    start(&fixture.state, json!([remote_step()])).await;
    let first = fixture.reply("execute", json!({"failure":"network"})).await;
    let check = fixture.reply("verify", json!({"failure":"unknown"})).await;
    assert_eq!(first["key"], check["key"]);
    let paused = fixture.until("interventionRequired").await;
    assert_eq!(paused["status"], "paused");
    assert_eq!(
        paused["steps"][0]["attempts"][0]["recovery"]["category"],
        "unknown"
    );
    drop(service);
    let service = fixture.launch(4000, "write");
    assert_eq!(frame(&fixture.state).await["runs"][0], paused);
    request(&fixture.state, json!({"op":"resume","id":1})).await;
    let check = fixture.reply("verify", json!({"failure":"absent"})).await;
    assert_eq!(first["key"], check["key"]);
    let waiting = fixture.until("retryScheduled").await;
    assert_eq!(waiting["retryAt"], 5000);
    drop(service);
    let _service = fixture.launch(5000, "write");
    let second = fixture.reply("execute", json!({"outputs":{"id":88}})).await;
    assert_ne!(first["key"], second["key"]);
    let done = fixture.until("succeeded").await;
    assert_eq!(done["steps"][0]["attempts"][1]["outputs"]["id"], 88);
}

#[tokio::test]
async fn only_the_surviving_session_reattaches_and_an_unresumable_session_never_relaunches() {
    let fixture = Remote::new();
    let service = fixture.launch(1000, "session");
    start(&fixture.state, json!([remote_step()])).await;
    let (start_request, _connection) = fixture.receive().await;
    assert_eq!(start_request["action"], "execute");
    drop(service);
    let _service = fixture.launch(2000, "session");
    let reattach = fixture
        .reply("reattach", json!({"outputs":{"id":55}}))
        .await;
    assert_eq!(reattach["key"], start_request["key"]);
    let run = fixture.until("succeeded").await;
    assert_eq!(run["steps"][0]["attempts"][0]["outputs"]["id"], 55);
    assert_eq!(run["steps"][0]["attempts"].as_array().unwrap().len(), 1);

    let fixture = Remote::new();
    let service = fixture.launch(1000, "session");
    start(&fixture.state, json!([remote_step()])).await;
    let (_, _connection) = fixture.receive().await;
    drop(service);
    let _service = fixture.launch(3000, "session");
    fixture
        .reply("reattach", json!({"failure":"unsupported"}))
        .await;
    let run = fixture.until("interventionRequired").await;
    assert_eq!(run["status"], "paused");
    assert!(
        run["steps"][0]["attempts"][0]["error"]
            .as_str()
            .unwrap()
            .contains("session")
    );
    let cancelled = request(&fixture.state, json!({"op":"cancel","id":1})).await;
    assert!(
        !cancelled["run"]["remainingEffects"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let retry = request(&fixture.state, json!({"op":"retry","id":1})).await;
    assert!(retry["error"].is_string(), "{retry}");
}

#[tokio::test]
async fn retrying_invalid_workflow_return_must_not_repeat_completed_work() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let source = json!({"file":"return.workflow.json"});
    let mut definition = workflow(
        json!([{"id":"deliver","result":{"id":4},"outputs":{"type":"object","properties":{"id":{"type":"integer"}},"required":["id"]}}]),
    );
    definition["outputs"] = json!({"type":"object","properties":{"id":{"type":"integer","minimum":8}},"required":["id"]});
    definition["result"] = json!({"id":"{{ steps.deliver.outputs.id }}"});
    let save = request(
        &state,
        json!({"op":"saveWorkflow","source":source,"definition":definition}),
    )
    .await;
    assert!(save["revision"].is_string(), "{save}");
    let reply = request(
        &state,
        json!({"op":"startWorkflow","source":source,"inputs":{}}),
    )
    .await;
    let run = approve(&state, &reply["run"]).await;
    assert_eq!(run["status"], "failed");
    assert_eq!(run["steps"][0]["attempts"][0]["status"], "succeeded");
    let retry = request(&state, json!({"op":"retry","id":1})).await;
    assert!(retry["error"].is_string(), "{retry}");
    assert_eq!(frame(&state).await["runs"][0], run);
}

#[tokio::test]
async fn invalid_outputs_are_missing_on_fallback_and_cannot_be_consumed_without_a_guard() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let mut steps = json!([
        {"id":"review","result":{"valid":"bad"},"outputs":{"type":"object","properties":{"valid":{"type":"boolean"}},"required":["valid"]},
         "recovery":{"invalidOutput":{"maxRetries":0,"fallback":"stop"}}},
        {"id":"stop","result":{"accepted":"{{ steps.review.outputs.valid }}"},"outputs":{"type":"object","properties":{"accepted":{"type":"boolean"}}}}
    ]);
    let bad=request(&state,json!({"op":"validateWorkflow","source":{"file":"recovery.workflow.json"},"definition":workflow(steps.clone())})).await;
    assert!(bad["error"].is_string(), "{bad}");
    steps[1]["result"]["accepted"] = json!("{{ steps.review.outputs.valid ?? false }}");
    let done = start(&state, steps).await;
    assert_eq!(
        done["steps"][1]["attempts"][0]["outputs"]["accepted"],
        false
    );
}

#[tokio::test]
async fn provider_can_request_a_new_attempt_for_a_stale_structured_result() {
    let fixture = Remote::new();
    let service = fixture.launch(1000, "session");
    start(&fixture.state, json!([remote_step()])).await;
    fixture
        .reply("execute", json!({"failure":"invalidOutput"}))
        .await;
    let mut client = connect(&fixture.state, json!({"op":"watch","after":0})).await;
    loop {
        let msg = receive(&mut client).await;
        let run = &msg["runs"][0];
        assert_ne!(
            run["steps"][0]["attempts"][0]["external"]["action"],
            "reattach"
        );
        if run["retryAt"].is_number() {
            assert_eq!(run["retryAt"], 2000);
            break;
        }
    }
    drop(service);
    let _service = fixture.launch(2000, "session");
    let correction = fixture.reply("execute", json!({"outputs":{"id":88}})).await;
    assert!(correction["prompt"].as_str().unwrap().contains("Correct"));
    let done = fixture.until("succeeded").await;
    assert_eq!(done["steps"][0]["attempts"][1]["outputs"]["id"], 88);
}

#[tokio::test]
async fn nested_retries_preserve_the_frozen_prompt_and_call_path() {
    let fixture = Remote::new();
    let state = &fixture.state;
    let service = fixture.launch(1000, "read");
    let step = remote_step();
    let mut child = workflow(json!([step]));
    child["outputs"] = step["outputs"].clone();
    child["result"] = json!({"id":"{{ steps.external.outputs.id }}"});
    let source = json!({"file":"child.workflow.json"});
    let saved = request(
        state,
        json!({"op":"saveWorkflow","source":source,"definition":child}),
    )
    .await;
    assert!(saved["revision"].is_string(), "{saved}");
    let call = json!({"id":"body","subworkflow":{"file":"child.workflow.json","scope":"global","inputs":{}},
        "outputs":step["outputs"],"loop":{"until":{"ref":"loop.index","equals":2}}});
    let root = start(state, json!([call])).await;
    approve(state, &root).await;
    fixture.reply("execute", json!({"outputs":{"id":1}})).await;
    let second = fixture.reply("execute", json!({"failure":"network"})).await;
    let waiting = fixture.until("retryScheduled").await;
    let calls = &waiting["steps"][0]["iterations"];
    assert_eq!(calls[0]["outputs"]["id"], 1);
    assert_eq!(calls[1]["retryAt"], 2000);
    child["steps"][0]["prompt"] = json!("Edited after launch");
    let saved=request(state,json!({"op":"saveWorkflow","source":source,"definition":child,"revision":saved["revision"]})).await;
    assert!(saved["revision"].is_string(), "{saved}");
    drop(service);
    let _service = fixture.launch(2000, "read");
    let retry = fixture.reply("execute", json!({"outputs":{"id":2}})).await;
    assert_eq!(retry["prompt"], "Get review");
    assert_eq!(retry["callPath"][0]["iteration"], 2);
    assert_eq!(retry["callPath"][0]["attempt"], 2);
    assert_ne!(second["key"], retry["key"]);
    let done = fixture.until("succeeded").await;
    assert_eq!(done["steps"][0]["iterations"][0], calls[0]);
    assert_eq!(done["steps"][0]["attempts"][0]["outputs"]["id"], 2);
}

#[tokio::test]
async fn exhausted_rate_limit_still_prevents_manual_retry_before_reset() {
    let fixture = Remote::new();
    let service = fixture.launch(1000, "read");
    let mut step = remote_step();
    step["recovery"] = json!({"rateLimit":{"maxRetries":0}});
    start(&fixture.state, json!([step])).await;
    fixture
        .reply("execute", json!({"failure":"rateLimit","resetAt":10000}))
        .await;
    let failed = fixture.until("failed").await;
    assert_eq!(
        failed["steps"][0]["attempts"][0]["recovery"]["resetAt"],
        10000
    );
    let early = request(&fixture.state, json!({"op":"retry","id":1})).await;
    assert!(early["error"].is_string());
    drop(service);
    let _service = fixture.launch(10000, "read");
    request(&fixture.state, json!({"op":"retry","id":1})).await;
    fixture.reply("execute", json!({"outputs":{"id":8}})).await;
    let done = fixture.until("succeeded").await;
    assert_eq!(done["steps"][0]["attempts"][1]["outputs"]["id"], 8);
}

#[tokio::test]
async fn a_bad_parent_return_cannot_invoke_a_completed_child_again() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let schema = json!({"type":"object","properties":{"id":{"type":"integer"}},"required":["id"]});
    let mut child = workflow(json!([{"id":"publish","result":{"id":4},"outputs":schema}]));
    child["outputs"] = schema.clone();
    child["result"] = json!({"id":"{{ steps.publish.outputs.id }}"});
    let saved = request(
        &state,
        json!({"op":"saveWorkflow","source":{"file":"child.workflow.json"},"definition":child}),
    )
    .await;
    assert!(saved["revision"].is_string());
    let source = json!({"file":"root.workflow.json"});
    let mut root = workflow(
        json!([{"id":"call","subworkflow":{"file":"child.workflow.json","scope":"global","inputs":{}},"outputs":schema}]),
    );
    root["outputs"] = schema;
    root["outputs"]["properties"]["id"]["minimum"] = json!(8);
    root["result"] = json!({"id":"{{ steps.call.outputs.id }}"});
    let saved = request(
        &state,
        json!({"op":"saveWorkflow","source":source,"definition":root}),
    )
    .await;
    assert!(saved["revision"].is_string());
    let reply = request(
        &state,
        json!({"op":"startWorkflow","source":source,"inputs":{}}),
    )
    .await;
    let gate = approve(&state, &reply["run"]).await;
    let run = approve(&state, &gate).await;
    assert_eq!(run["status"], "failed");
    let retry = request(&state, json!({"op":"retry","id":1})).await;
    assert!(retry["error"].is_string());
    assert_eq!(frame(&state).await["runs"][0], run);
}

#[tokio::test]
async fn replace_preserves_an_unresolved_write_for_verification_after_restart() {
    let fixture = Remote::new();
    let state = &fixture.state;
    let service = fixture.launch(1000, "write");
    let source = json!({"file":"replace.workflow.json"});
    let mut def = workflow(json!([remote_step()]));
    def["overlap"] = json!({"policy":"replace"});
    let saved = request(
        state,
        json!({"op":"saveWorkflow","source":source,"definition":def}),
    )
    .await;
    assert!(saved["revision"].is_string(), "{saved}");
    let start = json!({"op":"startWorkflow","source":source,"inputs":{}});
    let first = request(state, start.clone()).await;
    approve(state, &first["run"]).await;
    let (write, _lost) = fixture.receive().await;
    assert_eq!(write["action"], "execute");
    let in_flight = request(state, start.clone()).await;
    assert_eq!(in_flight["request"]["status"], "queued", "{in_flight}");
    assert_eq!(frame(state).await["runs"][0]["status"], "running");
    drop(service);
    let _service = fixture.launch(2000, "write");
    let check = fixture.reply("verify", json!({"failure":"unknown"})).await;
    assert_eq!(check["key"], write["key"]);
    let paused = fixture.until("interventionRequired").await;
    let replacement = request(state, start.clone()).await;
    assert_eq!(replacement["request"]["status"], "queued", "{replacement}");
    assert_eq!(frame(state).await["runs"], json!([paused]));
    request(state, json!({"op":"resume","id":1})).await;
    let verified = fixture.reply("verify", json!({"outputs":{"id":42}})).await;
    assert_eq!(verified["key"], write["key"]);
    fixture.until("succeeded").await;
    let mut watch = connect(state, json!({"op":"watch","after":0})).await;
    loop {
        let msg = receive(&mut watch).await;
        if msg["runs"][0]["id"] == 2 {
            assert_eq!(msg["runs"].as_array().unwrap().len(), 2);
            break;
        }
    }
}

#[tokio::test]
async fn alert_deadlines_fire_once_across_restart_without_a_connected_client() {
    let state = TempDir::new().unwrap();
    let service = launch_at(&state, Some(1000));
    let source = json!({"file":"alerts.workflow.json"});
    let mut def = workflow(
        json!([{"id":"work","waitSeconds":20,"result":{},"outputs":{"type":"object","properties":{}}}]),
    );
    def["notifications"] = json!({"stallSeconds":5,"thresholdSeconds":6});
    let saved = request(
        &state,
        json!({"op":"saveWorkflow","source":source,"definition":def}),
    )
    .await;
    assert!(saved["revision"].is_string(), "{saved}");
    let reply = request(
        &state,
        json!({"op":"startWorkflow","source":source,"inputs":{}}),
    )
    .await;
    approve(&state, &reply["run"]).await;
    drop(service);
    for at in [7000, 8000] {
        let _service = launch_at(&state, Some(at));
        let snapshot = frame(&state).await;
        for kind in ["stalled", "thresholdExceeded"] {
            assert_eq!(
                snapshot["events"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|e| e["kind"] == kind)
                    .count(),
                1,
                "{snapshot}"
            );
        }
    }
}

#[tokio::test]
async fn offline_linux_notifications_use_saved_preferences_and_fixed_text() {
    let state = TempDir::new().unwrap();
    let endpoint = state.path().join("alerts.sock");
    let listener = tokio::net::UnixListener::bind(&endpoint).unwrap();
    let service = launch_at(&state, Some(1000));
    let run=start(&state,json!([{"id":"work","waitSeconds":2,"result":{},"outputs":{"type":"object","properties":{}}}])).await;
    let prefs = request(
        &state,
        json!({"op":"setNotifications","id":run["id"],"native":true,"muted":[],"group":true}),
    )
    .await;
    assert_eq!(prefs["saved"], true, "{prefs}");
    drop(service);
    let _service = launch_configured(&state, Some(3000), true, |c| {
        c.env("AGENT_GRAPH_TEST_ALERT_SOCKET", &endpoint);
    });
    let (mut socket, _) =
        tokio::time::timeout(std::time::Duration::from_secs(4), listener.accept())
            .await
            .unwrap()
            .unwrap();
    use tokio::io::AsyncReadExt;
    let mut message = String::new();
    socket.read_to_string(&mut message).await.unwrap();
    assert_eq!(message, "Run #1 · Completion");
}

#[tokio::test]
async fn cancelling_an_unverified_write_never_releases_its_waiting_replacement() {
    let fixture = Remote::new();
    let state = &fixture.state;
    let _service = fixture.launch(1000, "write");
    let source = json!({"file":"replace.workflow.json"});
    let mut def = workflow(json!([remote_step()]));
    def["overlap"] = json!({"policy":"replace"});
    request(
        state,
        json!({"op":"saveWorkflow","source":source,"definition":def}),
    )
    .await;
    let start = json!({"op":"startWorkflow","source":source,"inputs":{}});
    let first = request(state, start.clone()).await;
    approve(state, &first["run"]).await;
    fixture.reply("execute", json!({"failure":"unknown"})).await;
    fixture.reply("verify", json!({"failure":"unknown"})).await;
    fixture.until("interventionRequired").await;
    let queued = request(state, start).await;
    assert_eq!(queued["request"]["status"], "queued");
    request(state, json!({"op":"cancel","id":1})).await;
    let mut watch = connect(state, json!({"op":"watch","after":0})).await;
    loop {
        let msg = receive(&mut watch).await;
        assert_eq!(
            msg["runs"].as_array().unwrap().len(),
            1,
            "Cancellation released an unresolved replacement"
        );
        if msg["events"].as_array().unwrap().iter().any(|e| {
            e["request"]["id"] == queued["request"]["id"] && e["request"]["status"] == "failed"
        }) {
            break;
        }
    }
}

#[tokio::test]
async fn unknown_write_requests_a_decision_with_no_viewer() {
    let fixture = Remote::new();
    let endpoint = fixture.state.path().join("alerts.sock");
    let listener = tokio::net::UnixListener::bind(&endpoint).unwrap();
    let _service = launch_configured(&fixture.state, Some(1000), true, |cmd| {
        cmd.env(
            "AGENT_GRAPH_TEST_ADAPTER",
            fixture.state.path().join("remote"),
        )
        .env("AGENT_GRAPH_TEST_KIND", "write")
        .env("AGENT_GRAPH_TEST_ALERT_SOCKET", &endpoint);
    });
    start(&fixture.state, json!([remote_step()])).await;
    let prefs = request(
        &fixture.state,
        json!({"op":"setNotifications","id":1,"native":true,"muted":[],"group":true}),
    )
    .await;
    assert_eq!(prefs["saved"], true);
    fixture.reply("execute", json!({"failure":"network"})).await;
    fixture.reply("verify", json!({"failure":"unknown"})).await;
    let (mut socket, _) =
        tokio::time::timeout(std::time::Duration::from_secs(3), listener.accept())
            .await
            .unwrap()
            .unwrap();
    use tokio::io::AsyncReadExt;
    let mut message = String::new();
    socket.read_to_string(&mut message).await.unwrap();
    assert_eq!(message, "Run #1 · Decisions");
}
