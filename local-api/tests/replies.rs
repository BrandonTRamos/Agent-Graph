use agent_graph_api::{Operation, Replies};
use tokio_tungstenite::tungstenite::http::header::InvalidHeaderValue;

#[tokio::test]
async fn invalid_token_is_a_recoverable_header_error() {
    let result = Replies::connect(Operation::Projects, Some("invalid\nvalue")).await;
    assert!(matches!(result, Err(error) if error.is::<InvalidHeaderValue>()));
}
