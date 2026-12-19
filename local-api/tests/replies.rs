use agent_graph_api::{Operation, Replies};
use tokio_tungstenite::tungstenite::http::header::InvalidHeaderValue;

#[tokio::test]
async fn invalid_token_is_a_recoverable_header_error() {
    let result = Replies::connect(Operation::Projects, Some("invalid\nvalue")).await;
    assert!(matches!(result, Err(error) if error.is::<InvalidHeaderValue>()));
}

#[test]
fn start_requests_default_to_isolation_and_reject_unknown_fields() -> anyhow::Result<()> {
    use agent_graph_api::WorkspaceMode;
    use serde_json::{from_value, json};
    let request = json!({"op":"startWorkflow","source":{"file":"demo.workflow.json"},
        "inputs":{},"retentionDays":0});
    assert!(matches!(
        from_value::<Operation>(request.clone())?,
        Operation::StartWorkflow {
            mode: WorkspaceMode::Isolated,
            retention_days: Some(0),
            revision: None,
            ..
        }
    ));
    let mut stale = request;
    stale["source"]["trust"] = json!("trusted");
    assert!(from_value::<Operation>(stale).is_err());
    Ok(())
}
