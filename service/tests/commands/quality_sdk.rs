use super::*;
use futures_util::StreamExt;
use std::{process::Command, time::Duration};

async fn check(missing: bool) {
    let mut f = Fixture::new().await;
    let sdk = f.state.path().join("agent-graph/developer-sdk");
    assert!(
        Command::new("cp")
            .arg("-a")
            .arg(std::env::var_os("AGENT_GRAPH_QUALITY_SDK").unwrap())
            .arg(&sdk)
            .status()
            .unwrap()
            .success()
    );
    if missing {
        fs::remove_file(sdk.join("bin/clippy-driver")).unwrap();
    }
    drop(f.service);
    f.service = launch_configured(&f.state, None, true, |cmd| {
        cmd.env_clear()
            .env("PATH", "/usr/bin")
            .env("AGENT_GRAPH_DEVELOPER_TOOLS", "gcc,sdk")
            .env("AGENT_GRAPH_SDK_LARGE_BUILDS", "1")
            .env("NPM_TOKEN", "synthetic");
    });
    let repo = f.repo.path();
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
    let head = git(repo, &["rev-parse", "HEAD"]);
    let mut build = step(
        r#"
test "$HOME" = /tmp && test ! -e /home && test -z "$NPM_TOKEN" || exit 90
if touch /sdk/probe 2>/dev/null; then exit 91; fi
test "$CARGO_NET_OFFLINE" = true && test "$npm_config_offline" = true || exit 92
node -e 'require("net").connect(443, "127.0.0.1").on("error", e => process.exit(e.code === "EPERM" ? 0 : 1))'
scripts/quality-offline
"#,
    );
    build["profile"] = json!("developer");
    build["command"]["cwd"] = json!(".");
    build["command"]["disposableOutputs"] = json!(["desktop/node_modules", "target/quality"]);
    build["command"]["timeoutSeconds"] = json!(900);
    f.run(json!([build])).await;
    let mut client = f.watch().await;
    let run = tokio::time::timeout(Duration::from_secs(1080), async {
        loop {
            let frame = client.next().await.unwrap().unwrap();
            let msg: Value = serde_json::from_str(frame.to_text().unwrap()).unwrap();
            let run = &msg["runs"][0];
            if !run["finishedAt"].is_null() {
                break run.clone();
            }
        }
    })
    .await
    .unwrap();
    let attempt = &run["steps"][0]["attempts"][0];
    let result = &attempt["outputs"];
    eprintln!("{result}");
    assert_eq!(result["timedOut"], false, "{attempt}");
    if missing {
        assert_eq!(result["exitCode"], 78);
        assert!(
            result["stdout"]
                .as_str()
                .unwrap()
                .contains("SETUP Missing clippy-driver")
        );
        return;
    }
    assert_eq!(result["exitCode"], 0, "{attempt}");
    let summary = result["stdout"].as_str().unwrap();
    assert!(summary.contains(&format!("Quality at {head} (clean)")));
    assert!(summary.contains("5/5 checks passed"));
    assert!(summary.lines().count() < 20);
    let ws = Path::new(run["workspace"]["path"].as_str().unwrap());
    assert_eq!(git(ws, &["rev-parse", "HEAD"]), head);
    assert_eq!(git(ws, &["status", "--porcelain"]), "");
    for path in ["desktop/node_modules", "target/quality"] {
        assert_eq!(
            run["workspace"]["outputManifest"][path]
                .as_str()
                .unwrap()
                .len(),
            64
        );
    }
}

#[tokio::test]
#[ignore = "requires a freshly staged AGENT_GRAPH_QUALITY_SDK on a Linux sandbox Host"]
async fn cold_checkout_passes_offline() {
    check(false).await;
}

#[tokio::test]
#[ignore = "requires a freshly staged AGENT_GRAPH_QUALITY_SDK on a Linux sandbox Host"]
async fn missing_component_stops_without_fallback() {
    check(true).await;
}
