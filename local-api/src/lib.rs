//! Local service protocol shared by the coordinator and its clients.
use anyhow::{Context, Result, bail};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{env, path::PathBuf};
use tokio::net::UnixStream;
use tokio_tungstenite::{WebSocketStream, client_async, tungstenite::Message};

#[derive(Clone, Deserialize, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum WorkspaceMode {
    #[default]
    Isolated,
    Existing,
    Current,
}

/// Omitting project selects the user's Global Workflow directory.
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub project: Option<PathBuf>,
    pub file: String,
}

#[derive(Deserialize, Serialize, PartialEq, PartialOrd)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    None,
    Observe,
    Operate,
    Override,
}

#[derive(Clone, Copy, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Trust {
    #[default]
    OnChange,
    EveryRun,
    Trusted,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
pub enum Operation {
    Grant {
        source: Source,
        label: String,
        author: bool,
        level: Level,
    },
    Revoke {
        source: Source,
        label: String,
    },
    Access {
        source: Source,
    },
    SetTriggers {
        source: Source,
        revision: String,
        label: Option<String>,
    },
    SetTrust {
        source: Source,
        trust: Trust,
    },
    Reimport {
        source: Source,
    },
    ExtendLoop {
        id: i64,
        decision: String,
        additional: u32,
        reason: String,
    },
    Decide {
        id: i64,
        decision: String,
        approve: bool,
        reason: String,
        #[serde(default)]
        remember: bool,
    },
    RegisterProject {
        path: PathBuf,
    },
    Projects,
    ListWorkflows,
    GithubReadiness {
        project: i64,
    },
    InspectWorkspace {
        id: i64,
    },
    RecoverWorkspace {
        id: i64,
    },
    CleanWorkspace {
        id: i64,
    },
    StartProject {
        project: i64,
        seconds: u32,
        #[serde(default)]
        mode: WorkspaceMode,
        branch: Option<String>,
        #[serde(rename = "retentionDays")]
        retention_days: Option<u16>,
    },
    OverrideStep {
        #[serde(rename = "callPath")]
        call_path: Option<Value>,
        id: i64,
        #[serde(rename = "stepId")]
        step_id: String,
        attempt: usize,
        reason: String,
        instructions: Option<String>,
        outputs: Option<Value>,
        branch: Option<String>,
    },
    Capabilities,
    Providers,
    SetNotifications {
        id: i64,
        native: bool,
        group: bool,
        muted: Vec<String>,
        from: Option<String>,
        until: Option<String>,
    },
    Prompt {
        source: Source,
        file: String,
        text: Option<String>,
        revision: Option<String>,
    },
    SessionAction {
        id: i64,
        turn: String,
        action: String,
        text: Option<String>,
    },
    WorkflowSchema,
    StartWorkflow {
        #[serde(default)]
        mode: WorkspaceMode,
        branch: Option<String>,
        #[serde(rename = "retentionDays")]
        retention_days: Option<u16>,
        trigger: Option<String>,
        source: Source,
        inputs: Value,
        revision: Option<String>,
    },
    ValidateWorkflow {
        source: Source,
        definition: Value,
    },
    LoadWorkflow {
        source: Source,
    },
    SaveWorkflow {
        source: Source,
        definition: Value,
        revision: Option<String>,
    },
    Start {
        seconds: u32,
    },
    Watch {
        after: i64,
    },
    Pause {
        id: i64,
    },
    Cancel {
        id: i64,
    },
    Retry {
        id: i64,
    },
    Resume {
        id: i64,
    },
}

pub fn xdg_home(variable: &str, default: &str) -> Result<PathBuf> {
    env::var_os(variable)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::var_os("HOME").map(|p| PathBuf::from(p).join(default)))
        .with_context(|| format!("Set HOME or {variable}"))
}
pub fn state_dir() -> Result<PathBuf> {
    Ok(xdg_home("XDG_STATE_HOME", ".local/state")?.join("agent-graph"))
}

pub struct Replies(WebSocketStream<UnixStream>);

impl Replies {
    /// One reply for an action, or an initial snapshot followed by live updates for Watch.
    pub async fn open(op: Operation) -> Result<Self> {
        Self::connect(op, None).await
    }

    pub async fn connect(op: Operation, token: Option<&str>) -> Result<Self> {
        use tokio_tungstenite::tungstenite::client::IntoClientRequest;
        let mut request = "ws://localhost/".into_client_request()?;
        if let Some(token) = token {
            request
                .headers_mut()
                .insert("Authorization", format!("Bearer {token}").parse()?);
        }
        let socket = UnixStream::connect(state_dir()?.join("control.sock")).await?;
        let (mut ws, _) = client_async(request, socket).await?;
        ws.send(Message::text(serde_json::to_string(&op)?)).await?;
        Ok(Self(ws))
    }

    pub async fn receive(&mut self) -> Result<Value> {
        let message = self.0.next().await.context("Service disconnected")??;
        let reply: Value = serde_json::from_str(message.to_text()?)?;
        if let Some(error) = reply["error"].as_str() {
            bail!("{error}");
        }
        Ok(reply)
    }
}

/// Shared detection patterns. The MCP envelope may contain structured
/// authorization objects, unlike shell output, so only match scalar secrets.
pub const SECRET_KEY: &str = r"token|password|secret|api[_-]?key|authorization|credential|private[_-]?key|access[_-]?key|cookie";
pub fn credential_pattern(envelope: bool) -> String {
    let assignment = if envelope {
        r#"(?: "\s*:\s*"[^"]+ | \s*[:=]\s*[^\s"']+ )"#
    } else {
        r#"["']?\s*[:=]\s*["']?[^\s"';]+"#
    };
    let scheme = if envelope {
        r#"\bbearer\s+[^\s"']+ | \bbasic\s+[a-z0-9+/]{12,}={0,2}"#
    } else {
        r#"(?:bearer|basic)\s+[^\s"']+"#
    };
    format!(
        r#"(?ix) {scheme} | (?:{SECRET_KEY}){assignment}
        | (?:gh[pousr]_|github_pat_|\bsk-|xox[baprs]-)[a-z0-9_-]{{8,}}
        | (?:AKIA|ASIA)[A-Z0-9]{{16}}
        | ://[^/\s]+:[^/\s]+@
        | -----BEGIN\s+.*PRIVATE\s+KEY-----"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio_tungstenite::tungstenite::protocol::Role;

    #[tokio::test]
    async fn replies_distinguish_empty_results_service_errors_and_invalid_json() -> Result<()> {
        let (client, peer) = UnixStream::pair()?;
        let mut replies =
            Replies(WebSocketStream::from_raw_socket(client, Role::Client, None).await);
        let mut service = WebSocketStream::from_raw_socket(peer, Role::Server, None).await;
        for data in [r#"{"runs":[]}"#, r#"{"error":"access denied"}"#, "{"] {
            service.send(Message::text(data)).await?;
        }
        assert_eq!(replies.receive().await?, json!({"runs":[]}));
        assert_eq!(
            replies
                .receive()
                .await
                .err()
                .map(|e| e.to_string())
                .as_deref(),
            Some("access denied")
        );
        assert!(matches!(replies.receive().await, Err(e) if e.is::<serde_json::Error>()));
        Ok(())
    }
}
