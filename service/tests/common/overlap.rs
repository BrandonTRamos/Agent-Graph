use super::{connect, receive};
use serde_json::json;
use tempfile::TempDir;

// Request 1 is a desktop start held at initial approval. A second request
// from the selected source must respect that same group. Only agent starts skip review.
pub async fn verify(state: &TempDir, kind: &str, policy: &str) {
    let mut stream = connect(state, json!({"op":"watch","after":0})).await;
    let mut cursor = 0;
    loop {
        let frame = receive(&mut stream).await;
        for e in frame["events"].as_array().unwrap() {
            let req = &e["request"];
            if e["kind"] != "trigger"
                || req["sourceKind"] != kind
                || req["id"] == 1
                || req["status"] == "requested"
            {
                continue;
            }
            if policy == "replace" && req["status"] == "queued" {
                continue;
            }
            assert_eq!(
                req["status"],
                match policy {
                    "skip" => "skipped",
                    "queue" => "queued",
                    _ => "started",
                },
                "{kind} {policy} {req}"
            );
            cursor = req["id"].as_i64().unwrap();
        }
        if cursor == 0 {
            continue;
        }
        let target: Vec<_> = frame["runs"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["snapshot"]["source"]["file"] == "triage.workflow.json")
            .collect();
        assert_eq!(
            target.len(),
            if matches!(policy, "parallel" | "replace") {
                2
            } else {
                1
            },
            "{kind} {policy}"
        );
        if kind == "agent" && matches!(policy, "parallel" | "replace") {
            assert_eq!(target[0]["status"], "running");
            assert!(target[0]["authorization"]["pending"].is_null());
        } else {
            assert_eq!(target[0]["authorization"]["pending"]["kind"], "start");
        }
        assert_eq!(
            target.last().unwrap()["status"],
            if policy == "replace" {
                "cancelled"
            } else {
                "paused"
            }
        );
        break;
    }
}
