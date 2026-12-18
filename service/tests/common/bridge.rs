use super::request;
use rmcp::{
    RoleClient, ServiceExt, model::CallToolRequestParams, service::RunningService,
    transport::TokioChildProcess,
};
use serde_json::{Value, json};
use tempfile::TempDir;

pub struct Client(pub RunningService<RoleClient, ()>);

impl Client {
    pub async fn connect(state: &TempDir, source: &Value, author: bool, level: &str) -> Self {
        let grant = request(
            state,
            json!({"op":"grant","source":source,"label":level,"author":author,"level":level}),
        )
        .await;
        Self::with_token(state, grant["token"].as_str().unwrap()).await
    }

    pub async fn with_token(state: &TempDir, token: &str) -> Self {
        Self::spawn(state, Some(token)).await
    }

    pub async fn spawn(state: &TempDir, token: Option<&str>) -> Self {
        let mut cmd = tokio::process::Command::new(env!("CARGO_BIN_EXE_agent-graph-mcp"));
        cmd.env("XDG_STATE_HOME", state.path())
            .env_remove("AGENT_GRAPH_TOKEN");
        if let Some(token) = token {
            cmd.env("AGENT_GRAPH_TOKEN", token);
        }
        Self(
            ().serve(TokioChildProcess::new(cmd).unwrap())
                .await
                .unwrap(),
        )
    }

    pub async fn call(&self, name: &'static str, arguments: Value) -> Value {
        let result = self
            .0
            .call_tool(
                CallToolRequestParams::new(name)
                    .with_arguments(arguments.as_object().unwrap().clone()),
            )
            .await
            .unwrap();
        let value = result.structured_content.unwrap();
        assert_eq!(
            result.is_error.unwrap_or(false),
            value.get("error").is_some(),
            "{value}"
        );
        value
    }
}
