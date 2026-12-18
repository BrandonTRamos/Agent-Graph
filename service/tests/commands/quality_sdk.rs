// Opt-in release checks. Run only on a trusted HEAD with disposable state.
use super::*;
use futures_util::StreamExt;
use std::{process::Command, time::Duration};

#[derive(Clone, Copy, PartialEq)]
enum Case {
    Valid,
    Desktop,
    Rust,
    Incomplete,
}

async fn candidate(case: Case) -> Fixture {
    let mut f = Fixture::new().await;
    drop(f.service);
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
    assert!(!sdk.is_symlink() && !sdk.join("bin").is_symlink());
    if case == Case::Incomplete {
        fs::remove_file(sdk.join("bin/clippy-driver")).unwrap();
    }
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
    // Same examples as desktop-checks.mjs and rust-checks.mjs.
    let (file, text) = match case {
        Case::Desktop => (
            "desktop/src/Alias.ts",
            "import { invoke as send } from \"@tauri-apps/api/core\";\nexport const watch = () => send(\"watch\");\n",
        ),
        Case::Rust => (
            "local-api/tests/fixture.rs",
            "#[test]\nfn check() {\n    let ready = true;\n    assert_eq!(ready, true);\n}\n",
        ),
        _ => return f,
    };
    fs::write(repo.join(file), text).unwrap();
    git(repo, &["add", file]);
    git(repo, &["commit", "-m", "fixture"]);
    f
}

async fn finished(f: &Fixture) -> Value {
    let mut client = f.watch().await;
    // A cold build and the read-only fingerprint verifier can both be quiet.
    tokio::time::timeout(Duration::from_secs(2700), async {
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
    .unwrap()
}

async fn check(case: Case, exit: i64, expected: &str) {
    let f = candidate(case).await;
    let head = git(f.repo.path(), &["rev-parse", "HEAD"]);
    let mut prepare = step("mkdir target; echo keep >target/draft");
    prepare["id"] = json!("prepare");
    prepare["profile"] = json!("developer");
    prepare["command"]["cwd"] = json!(".");
    prepare["next"] = json!([{"to":"check"}]);
    let mut build = step(
        r#"
test "$HOME" = /tmp && test ! -e /home && test -z "$NPM_TOKEN" || exit 90
if touch /sdk/probe 2>/dev/null; then exit 91; fi
test "$CARGO_NET_OFFLINE" = true && test "$npm_config_offline" = true || exit 92
node -e 'require("net").connect(443, "127.0.0.1", () => process.exit(1)).on("error", e => process.exit(e.code === "EPERM" ? 0 : 1))'
scripts/quality-offline
"#,
    );
    build["profile"] = json!("developer");
    build["command"]["cwd"] = json!(".");
    build["command"]["disposableOutputs"] = json!(["desktop/node_modules", "target/quality"]);
    build["command"]["timeoutSeconds"] = json!(1200);
    build["command"]["environment"] = json!({"CARGO_TARGET_DIR":"/workspace/target/quality"});
    let steps = if case == Case::Valid {
        let mut warm = build.clone();
        warm["id"] = json!("warm");
        build["next"] = json!([{"to":"warm"}]);
        json!([prepare, build, warm])
    } else {
        json!([prepare, build])
    };
    f.run(steps).await;
    let run = finished(&f).await;
    let steps = run["steps"].as_array().unwrap();
    assert_eq!(steps.len(), if case == Case::Valid { 3 } else { 2 });
    for step in &steps[1..] {
        let attempts = step["attempts"].as_array().unwrap();
        assert_eq!(attempts.len(), 1, "{step}");
        let result = &attempts[0]["outputs"];
        eprintln!("{result}");
        assert_eq!(result["timedOut"], false, "{step}");
        assert_eq!(result["exitCode"], exit, "{step}");
        assert_eq!(result["stderr"], "");
        let summary = result["stdout"].as_str().unwrap();
        assert!(summary.contains(expected) && summary.lines().count() < 20);
        if case != Case::Incomplete {
            assert!(summary.contains(&format!("Quality at {head} (clean)")));
        }
    }
    let ws = Path::new(run["workspace"]["path"].as_str().unwrap());
    assert_eq!(git(ws, &["rev-parse", "HEAD"]), head);
    assert_eq!(git(ws, &["status", "--porcelain"]), "");
    assert_eq!(
        fs::read_to_string(ws.join("target/draft")).unwrap(),
        "keep\n"
    );
    assert!(!ws.join("desktop/dist").exists() && !ws.join("desktop/src-tauri/gen").exists());
    if case == Case::Valid {
        assert_eq!(run["status"], "succeeded");
        for path in ["desktop/node_modules", "target/quality"] {
            assert_eq!(
                run["workspace"]["outputManifest"][path]
                    .as_str()
                    .unwrap()
                    .len(),
                64
            );
        }
        // Both output trees are certified, but unrelated ignored work blocks cleanup.
        let mut inspect = connect(&f.state, json!({"op":"inspectWorkspace","id":run["id"]})).await;
        let frame = tokio::time::timeout(Duration::from_secs(90), inspect.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let info: Value = serde_json::from_str(frame.to_text().unwrap()).unwrap();
        assert!(
            info["blocked"].as_str().unwrap().contains("Ignored"),
            "{info}"
        );
    } else {
        assert_eq!(run["status"], "failed");
        if case == Case::Incomplete {
            assert!(!ws.join("desktop/node_modules").exists());
            assert!(!ws.join("target/quality").exists());
        }
    }
}

#[tokio::test]
#[ignore = "requires a freshly staged AGENT_GRAPH_QUALITY_SDK on a Linux sandbox Host"]
async fn cold_and_warm_checkout_pass_offline() {
    check(Case::Valid, 0, "5/5 checks passed").await;
}

#[tokio::test]
#[ignore = "requires a freshly staged AGENT_GRAPH_QUALITY_SDK on a Linux sandbox Host"]
async fn missing_component_stops_without_fallback() {
    check(
        Case::Incomplete,
        78,
        "SETUP Missing clippy-driver. Restage the Developer SDK",
    )
    .await;
}

#[tokio::test]
#[ignore = "requires a freshly staged AGENT_GRAPH_QUALITY_SDK on a Linux sandbox Host"]
async fn aliased_service_bypass_matches_local_eslint() {
    check(Case::Desktop, 1, "desktop/src/Alias.ts:1:1 no-restricted-imports — Use invokeOperation or useService from desktop/src/service.ts.").await;
}

#[tokio::test]
#[ignore = "requires a freshly staged AGENT_GRAPH_QUALITY_SDK on a Linux sandbox Host"]
async fn boolean_assertion_matches_local_clippy() {
    check(Case::Rust, 101, "local-api/tests/fixture.rs:4:5 clippy::bool_assert_comparison — Use assert! with the condition.").await;
}
