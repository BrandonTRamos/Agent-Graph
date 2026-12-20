use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::{
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
    time::Duration,
};
use tempfile::TempDir;
use tokio::{
    net::UnixStream,
    time::{Instant, timeout_at},
};
use tokio_tungstenite::{WebSocketStream, client_async, tungstenite::Message};

pub type Client = WebSocketStream<UnixStream>;

pub struct Service(Child);

impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.0.kill();
        self.0.wait().unwrap();
    }
}

pub fn launch(state: &TempDir) -> Service {
    launch_at(state, None)
}

pub fn launch_at(state: &TempDir, at: Option<i64>) -> Service {
    launch_as(state, at, true)
}

#[allow(dead_code)]
pub fn launch_unprivileged(state: &TempDir) -> Service {
    launch_as(state, None, false)
}

fn launch_as(state: &TempDir, at: Option<i64>, desktop: bool) -> Service {
    launch_configured(state, at, desktop, |_| {})
}

pub fn launch_configured(
    state: &TempDir,
    at: Option<i64>,
    desktop: bool,
    configure: impl FnOnce(&mut Command),
) -> Service {
    // Stage the test client as the desktop alongside its own service binary.
    let service = std::path::Path::new(env!("CARGO_BIN_EXE_agent-graph-service"));
    let bin = tempfile::tempdir_in(service.parent().unwrap()).unwrap();
    let installed = bin.path().join("agent-graph-service");
    std::fs::hard_link(service, &installed).unwrap();
    let peer = if desktop {
        std::env::current_exe().unwrap()
    } else {
        service.to_owned()
    };
    std::fs::hard_link(peer, bin.path().join("agent-graph")).unwrap();
    let mut command = Command::new(installed);
    if let Some(at) = at {
        command.env("AGENT_GRAPH_TEST_NOW_MS", at.to_string());
    }
    configure(&mut command);
    // Preserve continuous coverage across fixture env_clear and abrupt shutdown.
    if let Some(path) = std::env::var_os("LLVM_PROFILE_FILE") {
        command.env("LLVM_PROFILE_FILE", path);
    }
    let mut child = command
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

pub async fn connect(state: &TempDir, request: Value) -> Client {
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

pub async fn receive(client: &mut Client) -> Value {
    receive_until(client, Instant::now() + Duration::from_secs(5)).await
}

pub async fn receive_until(client: &mut Client, deadline: Instant) -> Value {
    let frame = timeout_at(deadline, client.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    serde_json::from_str(frame.to_text().unwrap()).unwrap()
}

pub async fn request(state: &TempDir, operation: Value) -> Value {
    receive(&mut connect(state, operation).await).await
}

#[allow(dead_code)]
pub fn git(path: impl AsRef<std::path::Path>, args: &[&str]) -> String {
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

// Both offline suites exercise a disposable SDK and a committed source tree.
#[allow(dead_code)]
pub fn quality_checkout(state: &TempDir, repo: &TempDir, incomplete: bool) {
    let sdk = state.path().join("agent-graph/developer-sdk");
    assert!(
        Command::new("cp")
            .arg("-a")
            .arg(std::env::var_os("AGENT_GRAPH_QUALITY_SDK").unwrap())
            .arg(&sdk)
            .status()
            .unwrap()
            .success()
    );
    assert!(!sdk.is_symlink() && !sdk.join("bin").is_symlink());
    if incomplete {
        std::fs::remove_file(sdk.join("bin/clippy-driver")).unwrap();
    }
    git(
        repo,
        &[
            "fetch",
            "--no-tags",
            concat!(env!("CARGO_MANIFEST_DIR"), "/.."),
            "HEAD",
        ],
    );
    git(repo, &["checkout", "-B", "main", "FETCH_HEAD"]);
}

#[allow(dead_code)]
pub async fn approve(state: &TempDir, run: &Value) -> Value {
    let reply=request(state,serde_json::json!({"op":"decide","id":run["id"],"decision":run["authorization"]["pending"]["id"],"approve":true,"reason":"Test fixture"})).await;
    assert!(reply["run"].is_object(), "{reply}");
    reply["run"].clone()
}
