use agent_graph_api::{Operation, Replies};
use serde_json::Value;
use tauri::ipc::Channel;

#[tauri::command]
async fn watch(after: i64, updates: Channel<Value>) -> Result<(), String> {
    let mut stream = Replies::open(Operation::Watch { after })
        .await
        .map_err(|e| e.to_string())?;
    loop {
        let snapshot = stream.receive().await.map_err(|e| e.to_string())?;
        updates.send(snapshot).map_err(|e| e.to_string())?;
    }
}

#[tauri::command]
async fn act(operation: Operation) -> Result<Value, String> {
    let mut replies = Replies::open(operation).await.map_err(|e| e.to_string())?;
    replies.receive().await.map_err(|e| e.to_string())
}

// Never pass provider output, project names or repository content to the
// notification daemon. The WebView owns the authorized destination.
#[tauri::command]
async fn notify(window: tauri::Window, run: u64, category: String) -> Result<bool, ()> {
    if !category
        .chars()
        .all(|c| c.is_ascii_alphabetic() || c == ' ')
        || category.len() > 32
    {
        return Err(());
    }
    let result = tauri::async_runtime::spawn_blocking(move || {
        std::process::Command::new("notify-send")
            .args([
                "--app-name=Agent Graph",
                "--expire-time=8000",
                "--action=default=Open",
                "Agent Graph",
                &format!("Run #{run} · {category}"),
            ])
            .output()
    })
    .await
    .map_err(|_| ())?
    .map_err(|_| ())?;
    if !result.status.success() {
        return Err(());
    }
    if result.stdout.trim_ascii() == b"default" {
        let _ = window.unminimize();
        let _ = window.set_focus();
        return Ok(true);
    }
    Ok(false)
}

// Only open canonical GitHub Actions URLs. Never launch a remote-provided log URL.
#[tauri::command]
async fn open_actions_run(owner: String, repository: String, id: String) -> Result<(), ()> {
    let valid = |s: &str| {
        !s.is_empty()
            && !s.starts_with('.')
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    };
    if !valid(&owner) || !valid(&repository) {
        return Err(());
    }
    let id = id.parse::<u64>().map_err(|_| ())?;
    tauri::async_runtime::spawn_blocking(move || {
        std::process::Command::new("xdg-open")
            .arg(format!(
                "https://github.com/{owner}/{repository}/actions/runs/{id}"
            ))
            .status()
            .map_err(|_| ())?
            .success()
            .then_some(())
            .ok_or(())
    })
    .await
    .map_err(|_| ())?
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            watch,
            act,
            notify,
            open_actions_run
        ])
        .run(tauri::generate_context!())
        .expect("Could not launch Agent Graph");
}
