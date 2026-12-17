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

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![watch, act])
        .run(tauri::generate_context!())
        .expect("Could not launch Agent Graph");
}
