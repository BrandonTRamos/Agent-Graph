use super::*;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt, symlink};

pub(super) fn export(f: &Fixture, name: &str, marker: &str) {
    let root = f.state.path().join("agent-graph").join(name);
    fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
    fs::write(root.join("marker"), marker).unwrap();
}

async fn probe(mut f: Fixture, mappings: &str, profile: &str) -> Value {
    drop(f.service);
    f.service = launch_configured(&f.state, None, true, |cmd| {
        cmd.env("AGENT_GRAPH_DEVELOPER_TOOLS", "sdk")
            .env("AGENT_GRAPH_PROJECT_SDKS", mappings);
    });
    let mut command = step(
        r#"test -z "$AGENT_GRAPH_PROJECT_SDKS"
if test -d /sdk; then
  if touch /sdk/write 2>/dev/null; then exit 1; fi
  cat /sdk/marker
else
  echo absent
fi"#,
    );
    command["profile"] = json!(profile);
    f.run(json!([command])).await;
    f.done().await
}

#[tokio::test]
async fn registered_source_selects_only_its_own_read_only_export() {
    let f = Fixture::new().await;
    export(&f, "developer-sdk", "legacy");
    export(&f, "developer-sdk-alpha", "selected");
    export(&f, "developer-sdk-beta", "other");
    let map = json!({(f.repo.path().to_str().unwrap()):"alpha", "/workspace":"beta"});
    let run = probe(f, &map.to_string(), "developer").await;
    assert_eq!(run["status"], "succeeded", "{run}");
    assert_eq!(
        run["steps"][0]["attempts"][0]["outputs"]["stdout"],
        "selected"
    );
}

#[tokio::test]
async fn unmapped_projects_keep_the_default_and_read_only_steps_get_no_sdk() {
    for (profile, expected) in [("developer", "legacy"), ("readOnly", "absent\n")] {
        let f = Fixture::new().await;
        export(&f, "developer-sdk", "legacy");
        let run = probe(f, r#"{"/another/project":"alpha"}"#, profile).await;
        assert_eq!(run["status"], "succeeded", "{run}");
        assert_eq!(
            run["steps"][0]["attempts"][0]["outputs"]["stdout"],
            expected
        );
    }
}

#[tokio::test]
async fn broken_project_configuration_never_runs_with_the_default() {
    for name in ["missing", "../escape", "link", "public", "malformed"] {
        let f = Fixture::new().await;
        export(&f, "developer-sdk", "legacy");
        let root = f.state.path().join("agent-graph");
        symlink("developer-sdk", root.join("developer-sdk-link")).unwrap();
        export(&f, "developer-sdk-public", "public");
        fs::set_permissions(
            root.join("developer-sdk-public"),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        let map = if name == "malformed" {
            "{".to_owned()
        } else {
            json!({(f.repo.path().to_str().unwrap()):name}).to_string()
        };
        let run = probe(f, &map, "developer").await;
        let attempt = &run["steps"][0]["attempts"][0];
        assert_eq!(run["status"], "failed", "{name}: {attempt}");
        assert!(
            attempt["error"].as_str().unwrap().contains("SDK"),
            "{name}: {attempt}"
        );
        assert!(attempt["outputs"]["stdout"].is_null(), "{name}: {attempt}");
    }
}
