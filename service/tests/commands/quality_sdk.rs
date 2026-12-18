// Opt-in release checks. Run only on a trusted HEAD with disposable state.
use super::*;
use futures_util::StreamExt;
use std::time::Duration;

async fn candidate(incomplete: bool) -> Fixture {
    let mut f = Fixture::new().await;
    drop(f.service);
    quality_checkout(&f.state, &f.repo, incomplete);
    f.service = launch_configured(&f.state, None, true, |cmd| {
        cmd.env_clear()
            .env("PATH", "/usr/bin")
            .env("AGENT_GRAPH_DEVELOPER_TOOLS", "gcc,sdk")
            .env("AGENT_GRAPH_SDK_LARGE_BUILDS", "1")
            .env("NPM_TOKEN", "synthetic");
    });
    f
}

fn violation(f: &Fixture, file: &str, text: &str) {
    fs::write(f.repo.path().join(file), text).unwrap();
    git(&f.repo, &["add", file]);
    git(&f.repo, &["commit", "-m", "fixture"]);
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

async fn check(f: &Fixture, exit: i64, expected: &str) -> Value {
    run_quality(f, exit, expected, false).await
}

async fn run_quality(f: &Fixture, exit: i64, expected: &str, precheck: bool) -> Value {
    let head = git(f.repo.path(), &["rev-parse", "HEAD"]);
    let mut prepare = step(if precheck {
        "mkdir -p target/quality; echo keep >target/draft; echo private >target/quality/notes"
    } else {
        "mkdir target; echo keep >target/draft"
    });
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
    build["command"]["timeoutSeconds"] = json!(1200);
    if !precheck {
        build["command"]["disposableOutputs"] = json!(["desktop/node_modules", "target/quality"]);
        build["command"]["environment"] = json!({"CARGO_TARGET_DIR":"/workspace/target/quality"});
    }
    let steps = if exit == 0 {
        let mut warm = build.clone();
        warm["id"] = json!("warm");
        build["next"] = json!([{"to":"warm"}]);
        json!([prepare, build, warm])
    } else {
        json!([prepare, build])
    };
    f.run(steps).await;
    let run = finished(f).await;
    let steps = run["steps"].as_array().unwrap();
    assert_eq!(steps.len(), if exit == 0 { 3 } else { 2 });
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
        if exit != 78 {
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
    assert_eq!(
        run["status"],
        if exit == 0 { "succeeded" } else { "failed" }
    );
    run
}

#[tokio::test]
#[ignore = "requires a freshly staged AGENT_GRAPH_QUALITY_SDK on a Linux sandbox Host"]
async fn cold_and_warm_checkout_pass_offline() {
    let f = candidate(false).await;
    let run = check(&f, 0, "5/5 checks passed").await;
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
}

#[tokio::test]
#[ignore = "requires a freshly staged AGENT_GRAPH_QUALITY_SDK on a Linux sandbox Host"]
async fn missing_component_stops_without_fallback() {
    let f = candidate(true).await;
    let run = check(
        &f,
        78,
        "SETUP Missing clippy-driver. Restage the Developer SDK",
    )
    .await;
    let ws = Path::new(run["workspace"]["path"].as_str().unwrap());
    assert!(!ws.join("desktop/node_modules").exists());
    assert!(!ws.join("target/quality").exists());
}

#[tokio::test]
#[ignore = "requires a freshly staged AGENT_GRAPH_QUALITY_SDK on a Linux sandbox Host"]
async fn aliased_service_bypass_matches_local_eslint() {
    let f = candidate(false).await;
    let fixture: Value =
        serde_json::from_str(include_str!("../fixtures/delivery-quality.json")).unwrap();
    violation(
        &f,
        fixture["path"].as_str().unwrap(),
        fixture["bad"].as_str().unwrap(),
    );
    check(&f, 1, fixture["finding"].as_str().unwrap()).await;
}

#[tokio::test]
#[ignore = "requires a freshly staged AGENT_GRAPH_QUALITY_SDK on a Linux sandbox Host"]
async fn boolean_assertion_matches_local_clippy() {
    let f = candidate(false).await;
    violation(
        &f,
        "local-api/tests/fixture.rs",
        "#[test]\nfn check() {\n    let ready = true;\n    assert_eq!(ready, true);\n}\n",
    );
    check(&f, 101, "local-api/tests/fixture.rs:4:5 clippy::bool_assert_comparison — Use assert! with the condition.").await;
}

#[tokio::test]
#[ignore = "requires a freshly staged AGENT_GRAPH_QUALITY_SDK on a Linux sandbox Host"]
async fn failed_precheck_removes_only_its_private_build() {
    let f = candidate(false).await;
    violation(
        &f,
        "local-api/tests/precheck.rs",
        "compile_error!(\"fixture\");\n",
    );
    let run = run_quality(&f, 101, "local-api/tests/precheck.rs:1:1 rustc", true).await;
    let target = Path::new(run["workspace"]["path"].as_str().unwrap()).join("target");
    assert_eq!(
        fs::read_to_string(target.join("quality/notes")).unwrap(),
        "private\n"
    );
    assert_eq!(fs::read_dir(target.join("quality")).unwrap().count(), 1);
    assert_eq!(fs::read_dir(target).unwrap().count(), 2);
}
