use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
    time::Duration,
};
use tempfile::TempDir;
use tokio::{net::UnixStream, time::timeout};
use tokio_tungstenite::{WebSocketStream, client_async, tungstenite::Message};

type Client = WebSocketStream<UnixStream>;

struct Service(Child);

impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.0.kill();
        self.0.wait().unwrap();
    }
}

fn launch(state: &TempDir) -> Service {
    let mut child = Command::new(env!("CARGO_BIN_EXE_agent-graph-service"))
        .env("XDG_STATE_HOME", state.path())
        .env("XDG_CONFIG_HOME", state.path())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert!(line.starts_with("Ready"), "Service failed to start");
    Service(child)
}

async fn connect(state: &TempDir, request: Value) -> Client {
    let socket = UnixStream::connect(state.path().join("agent-graph/control.sock"))
        .await
        .unwrap();
    let (mut client, _) = client_async("ws://localhost/", socket).await.unwrap();
    client
        .send(Message::text(request.to_string()))
        .await
        .unwrap();
    client
}

async fn receive(client: &mut Client) -> Value {
    let frame = timeout(Duration::from_secs(5), client.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    serde_json::from_str(frame.to_text().unwrap()).unwrap()
}

async fn request(state: &TempDir, operation: Value) -> Value {
    receive(&mut connect(state, operation).await).await
}

#[tokio::test]
async fn start_wait_run_on_local_coordinator() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let reply = request(&state, json!({"op":"start","seconds":30})).await;
    let run = &reply["run"];
    assert!(run["id"].is_number());
    assert_eq!(run["status"], "running");
    assert!(run["startedAt"].is_number());
    assert_eq!(
        run["coordinator"],
        hostname::get().unwrap().to_string_lossy().as_ref()
    );
    let step = &run["steps"][0];
    assert_eq!(step["id"], "wait");
    assert_eq!(step["host"], run["coordinator"]);
    assert_eq!(step["attempts"][0]["status"], "running");
    assert_eq!(step["attempts"][0]["number"], 1);
}

#[tokio::test]
async fn no_clients_needed_for_completion_and_reconnect_only_replays_missed_events() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let start = request(&state, json!({"op":"start","seconds":1})).await;
    let initial = request(&state, json!({"op":"watch","after":0})).await;
    assert_eq!(initial["runs"][0], start["run"]);
    assert_eq!(initial["events"][0]["kind"], "started");
    let cursor = &initial["cursor"];

    // No client connected through the deadline. The recorded end must predate reconnect.
    let due = start["run"]["steps"][0]["attempts"][0]["dueAt"]
        .as_u64()
        .unwrap();
    let now = || std::time::UNIX_EPOCH.elapsed().unwrap().as_millis() as u64;
    tokio::time::sleep(Duration::from_millis((due + 500).saturating_sub(now()))).await;
    let reconnect_at = now();
    let restored = request(&state, json!({"op":"watch","after":cursor})).await;
    let run = &restored["runs"][0];
    assert_eq!(run["id"], start["run"]["id"]);
    assert_eq!(run["status"], "succeeded");
    let end = run["finishedAt"].as_u64().unwrap();
    assert!(end >= due && end < reconnect_at);
    assert_eq!(run["steps"][0]["attempts"][0]["output"], "Waited 1 s");
    let events = restored["events"].as_array().unwrap();
    assert_eq!(
        events.iter().map(|e| &e["kind"]).collect::<Vec<_>>(),
        ["stepSucceeded", "succeeded"]
    );
    assert!(events[0]["seq"].as_i64() > cursor.as_i64());
    assert!(events[1]["seq"].as_i64() > events[0]["seq"].as_i64());
    assert_eq!(events[1]["seq"], restored["cursor"]);
    let again = request(&state, json!({"op":"watch","after":restored["cursor"]})).await;
    assert_eq!(again["runs"], restored["runs"]);
    assert_eq!(again["events"], json!([]));
}

#[tokio::test]
async fn pause_allows_active_wait_to_finish_but_holds_next_step_until_resume() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let mut live = connect(&state, json!({"op":"watch","after":0})).await;
    assert_eq!(receive(&mut live).await["events"], json!([]));
    let start = request(&state, json!({"op":"start","seconds":1})).await;
    let id = &start["run"]["id"];
    assert_eq!(receive(&mut live).await["runs"][0]["id"], *id);
    let paused = request(&state, json!({"op":"pause","id":id})).await;
    assert_eq!(paused["run"]["status"], "paused");
    assert_eq!(
        paused["run"]["steps"][0]["attempts"][0]["status"],
        "running"
    );
    assert_eq!(receive(&mut live).await["events"][0]["kind"], "paused");
    let waited = receive(&mut live).await;
    assert_eq!(waited["events"][0]["kind"], "stepSucceeded");
    let run = &waited["runs"][0];
    assert_eq!(run["status"], "paused");
    assert_eq!(run["steps"][0]["attempts"][0]["status"], "succeeded");
    assert_eq!(run["steps"][1]["attempts"], json!([]));
    let resumed = request(&state, json!({"op":"resume","id":id})).await;
    assert_eq!(resumed["run"]["status"], "succeeded");
    assert_eq!(
        resumed["run"]["steps"][1]["attempts"][0]["status"],
        "succeeded"
    );
    let latest = receive(&mut live).await;
    assert_eq!(latest["events"][0]["kind"], "resumed");
    assert_eq!(latest["events"][1]["kind"], "succeeded");
    assert_eq!(latest["events"][1]["stepId"], "report");
}

#[tokio::test]
async fn cancellation_and_retry_survive_restart_and_only_the_new_attempt_completes() {
    let state = TempDir::new().unwrap();
    let service = launch(&state);
    let start = request(&state, json!({"op":"start","seconds":2})).await;
    let id = &start["run"]["id"];
    let cancel = request(&state, json!({"op":"cancel","id":id})).await;
    assert_eq!(cancel["run"]["status"], "cancelled");
    assert_eq!(cancel["run"]["remainingEffects"], json!([]));
    let original = &cancel["run"]["steps"][0]["attempts"][0];
    assert_eq!(original["status"], "cancelled");
    assert!(original["finishedAt"].is_number());
    let retry = request(&state, json!({"op":"retry","id":id})).await;
    assert_eq!(retry["run"]["status"], "running");
    assert_eq!(retry["run"]["steps"][0]["attempts"][1]["number"], 2);
    drop(service);
    let _restarted = launch(&state);
    let mut watch = connect(&state, json!({"op":"watch","after":0})).await;
    let snapshot = receive(&mut watch).await;
    assert_eq!(snapshot["runs"][0], retry["run"]);
    assert_eq!(snapshot["events"][1]["kind"], "cancelled");
    assert_eq!(snapshot["events"][1]["remainingEffects"], json!([]));
    assert_eq!(snapshot["events"][2]["kind"], "retried");
    let done = receive(&mut watch).await;
    assert_eq!(done["runs"][0]["status"], "succeeded");
    assert_eq!(done["events"][0]["attempt"], 2);
    let attempts = &done["runs"][0]["steps"][0]["attempts"];
    assert_eq!(attempts[0], *original);
    assert_eq!(attempts[1]["status"], "succeeded");
    assert_eq!(attempts.as_array().unwrap().len(), 2);
    assert!(request(&state, json!({"op":"cancel","id":id})).await["error"].is_string());
}

#[tokio::test]
async fn invalid_requests_leave_the_stream_unchanged() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    for op in [
        json!({"op":"start","seconds":0}),
        json!({"op":"start","seconds":86401}),
        json!({"op":"start","seconds":1.5}),
        json!({"op":"pause","id":999}),
        json!({"op":"watch","after":-1}),
        json!({"op":"watch","after":1}),
    ] {
        let result = request(&state, op.clone()).await;
        assert!(result["error"].is_string(), "{op} returned {result}");
    }
    assert_eq!(
        request(&state, json!({"op":"watch","after":0})).await,
        json!({"cursor":0,"runs":[],"events":[]})
    );
}

#[tokio::test]
async fn websocket_keepalive_preserves_live_activity() {
    let state = TempDir::new().unwrap();
    let _service = launch(&state);
    let mut live = connect(&state, json!({"op":"watch","after":0})).await;
    assert_eq!(receive(&mut live).await["cursor"], 0);
    live.send(Message::Ping(vec![42].into())).await.unwrap();
    let reply = timeout(Duration::from_secs(3), live.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(reply, Message::Pong(vec![42].into()));
    let start = request(&state, json!({"op":"start","seconds":30})).await;
    assert_eq!(receive(&mut live).await["runs"][0], start["run"]);
}

#[tokio::test]
async fn expired_wait_recovers_before_reconnect_without_repeating_finished_steps() {
    let state = TempDir::new().unwrap();
    let service = launch(&state);
    for _ in 0..5 {
        request(&state, json!({"op":"start","seconds":1})).await;
    }
    let other = request(&state, json!({"op":"start","seconds":1})).await;
    let start = request(&state, json!({"op":"start","seconds":1})).await;
    let id = &start["run"]["id"];
    let paused = request(&state, json!({"op":"pause","id":id})).await;
    drop(service);
    let deadline = paused["run"]["steps"][0]["attempts"][0]["dueAt"]
        .as_u64()
        .unwrap();
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis() as u64;
    tokio::time::sleep(Duration::from_millis(deadline.saturating_sub(now))).await;
    let _restarted = launch(&state);
    let recovered = request(&state, json!({"op":"watch","after":0})).await;
    assert_eq!(recovered["runs"][1]["id"], other["run"]["id"]);
    for previous in &recovered["runs"].as_array().unwrap()[1..] {
        assert_eq!(previous["status"], "succeeded");
    }
    let run = &recovered["runs"][0];
    assert_eq!(run["status"], "paused");
    assert_eq!(run["steps"][0]["attempts"][0]["status"], "succeeded");
    assert_eq!(run["steps"][1]["attempts"], json!([]));
    let cancelled = request(&state, json!({"op":"cancel","id":id})).await;
    assert_eq!(cancelled["run"]["status"], "cancelled");
    let retry = request(&state, json!({"op":"retry","id":id})).await;
    assert_eq!(retry["run"]["status"], "succeeded");
    assert_eq!(retry["run"]["steps"][0], run["steps"][0]);
    assert_eq!(retry["run"]["steps"][1]["attempts"][0]["number"], 1);
}

#[path = "runs/workflows.rs"]
mod workflows;
