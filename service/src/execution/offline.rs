//! The Host-pinned Linux test Command. No Workflow-controlled mounts or Host argv.
use super::{
    Boundary, LaunchLimits, large_builds_enabled, launch, private_directory, sdk_directory,
    syscall_filter,
};
use crate::{execution, workspace::Workspace};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    os::fd::AsRawFd,
    path::{Component, Path, PathBuf},
    process::Command,
};

const COMMAND: &str = "agent-graph-offline-tests";
const SETUP: &str =
    "SETUP Configure the project-specific offline test image and SDK with large builds enabled";

pub(crate) fn reserved(config: &Value) -> bool {
    config["argv"][0] == COMMAND
}

pub(crate) fn check_integration(config: &Value) -> Result<()> {
    ensure!(
        !reserved(&config["validation"]),
        "{COMMAND} requires a separate Developer Command Step. Choose a different parallel integration validation command."
    );
    Ok(())
}

fn hash(text: &str, size: usize) -> bool {
    text.len() == size
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

pub(crate) fn validate(profile: &Value, config: &Value) -> Result<()> {
    let probe = shape(profile, config)?;
    let env = &config["environment"];
    let head = env["AG_HEAD"].as_str().unwrap_or_default();
    ensure!(
        hash(head, 40) || (config["resolveEnvironment"] == true && head.starts_with("{{")),
        "Expected a commit or resolved AG_HEAD reference"
    );
    if !probe {
        let mut seen = BTreeSet::new();
        let groups = env["AG_TEST_GROUPS"].as_str().unwrap_or_default();
        ensure!(
            config["resolveEnvironment"] == true
                && env["AG_TEST_CONTEXT"] == "service-v1"
                && hash(env["AG_TEST_INVENTORY"].as_str().unwrap_or_default(), 64)
                && groups.split(',').all(|name| (1..=32).contains(&name.len())
                    && name.bytes().all(|b| b.is_ascii_lowercase())
                    && seen.insert(name)),
            "Expected service-v1 context resolution, group names and inventory pin"
        );
    }
    Ok(())
}

fn shape(profile: &Value, config: &Value) -> Result<bool> {
    let probe = config["argv"] == json!([COMMAND, "probe"]);
    let env = &config["environment"];
    ensure!(
        profile == "developer"
            && (probe || config["argv"] == json!([COMMAND]))
            && config.get("cwd").is_none_or(|cwd| cwd == ".")
            && config.get("disposableOutputs").is_none()
            && env
                .as_object()
                .is_some_and(|map| map.len() == if probe { 1 } else { 4 })
            && env["AG_HEAD"].is_string()
            && (probe
                || ["AG_TEST_CONTEXT", "AG_TEST_GROUPS", "AG_TEST_INVENTORY"]
                    .iter()
                    .all(|k| env[*k].is_string())),
        "SETUP Invalid offline test Command"
    );
    Ok(probe)
}

fn binding(source: &Path) -> Result<(PathBuf, String)> {
    let mut pins: BTreeMap<PathBuf, (PathBuf, String)> =
        serde_json::from_str(&std::env::var("AGENT_GRAPH_OFFLINE_TESTS")?)?;
    for (root, (image, pin)) in &pins {
        ensure!(
            [root, image]
                .iter()
                .all(|path| path.is_absolute()
                    && !path.components().any(|c| c == Component::ParentDir))
                && hash(pin, 64),
            "{SETUP}"
        );
    }
    pins.remove(source).context(SETUP)
}

pub(crate) fn resources(source: Option<&Path>) -> Value {
    let pin = source
        .and_then(|root| binding(root).ok())
        .map(|(_, pin)| pin);
    json!({"workspace":"readOnly","tools":["offlineLinux","sdk"],"imageSdkSha256":pin,
        "network":"loopback","nestedUserNamespaces":true,"subprocesses":true,"credentials":[],
        "scratch":"/tmp","limits":{"cpus":8,"memoryBytes":32_u64<<30,"swapBytes":0,
        "tasks":2048,"scratchBytes":24_u64<<30,"fileBytes":1<<30,"openFiles":4096}})
}

pub(super) fn spawn(ws: &Workspace, profile: &Value, config: &Value) -> Result<execution::Guard> {
    let probe = shape(profile, config)?;
    let policy = execution::ensure_enforceable(profile)?;
    ensure!(
        large_builds_enabled()
            && policy["tools"]
                .as_array()
                .is_some_and(|tools| tools.iter().any(|t| t == "sdk")),
        "{SETUP}"
    );
    let (path, pin) = binding(&ws.source).context(SETUP)?;
    let image = private_directory(&path).context(SETUP)?;
    let export = sdk_directory(&ws.source)?;
    ensure!(
        export.file_name().is_some_and(|n| n != "developer-sdk"),
        "{SETUP}"
    );
    let sdk = private_directory(&export).context(SETUP)?;
    let workspace = ws.open_for_step(false)?;
    let info = execution::teardown::record()?;
    let (reaped, lifetime) = io::pipe()?;
    let filter = syscall_filter(true, false, Boundary::TestLinux)?;
    let mut cmd = Command::new("/usr/bin/systemd-run");
    cmd.env_clear()
        .env("PATH", "/usr/bin")
        .env(
            "XDG_RUNTIME_DIR",
            format!("/run/user/{}", unsafe { libc::geteuid() }),
        )
        .args([
            "--user",
            "--quiet",
            "--scope",
            "-p",
            "CPUQuota=800%",
            "-p",
            "TasksMax=2048",
            "-p",
            "MemoryMax=32G",
            "-p",
            "MemorySwapMax=0",
            "/usr/bin/python3",
            "-IS",
            "-c",
            include_str!("offline.py"),
            &pin,
            &image.as_raw_fd().to_string(),
            &sdk.as_raw_fd().to_string(),
            "--unshare-user",
            "--unshare-all",
            "--cap-drop",
            "ALL",
            "--new-session",
            "--die-with-parent",
            "--info-fd",
            &info.as_raw_fd().to_string(),
            "--sync-fd",
            &lifetime.as_raw_fd().to_string(),
            "--ro-bind-fd",
            &image.as_raw_fd().to_string(),
            "/",
            "--ro-bind-fd",
            &sdk.as_raw_fd().to_string(),
            "/sdk",
            "--ro-bind-fd",
            &workspace.as_raw_fd().to_string(),
            "/input",
            "--proc",
            "/proc",
            "--dev",
            "/dev",
            "--size",
            "25769803776",
            "--tmpfs",
            "/tmp",
            "--hostname",
            "offline",
            "--clearenv",
            "--chdir",
            "/tmp",
            "--seccomp",
            &filter.as_raw_fd().to_string(),
            "--setenv",
            "HOME",
            "/tmp/home",
            "--setenv",
            "PATH",
            "/sdk/bin:/usr/bin:/bin",
        ]);
    if probe {
        cmd.args(["--setenv", "AG_ISOLATION_PROBE", "1"]);
    }
    for (key, value) in config["environment"].as_object().context(SETUP)? {
        cmd.args(["--setenv", key, value.as_str().context(SETUP)?]);
    }
    cmd.args(["--", "/bin/sh", "-ec", include_str!("offline.sh")]);
    let fds = vec![
        image.as_raw_fd(),
        sdk.as_raw_fd(),
        workspace.as_raw_fd(),
        info.as_raw_fd(),
        lifetime.as_raw_fd(),
        filter.as_raw_fd(),
    ];
    let child = launch(cmd, fds, LaunchLimits::TestScope)?;
    Ok(execution::Guard {
        child,
        reaped,
        info: Some(info),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offline_command_accepts_only_the_pinned_context_and_unique_groups() {
        let profile = json!("developer");
        let config = json!({"argv":[COMMAND],"resolveEnvironment":true,"environment":{
            "AG_HEAD":"a".repeat(40),"AG_TEST_INVENTORY":"0".repeat(64),
            "AG_TEST_GROUPS":"service,api","AG_TEST_CONTEXT":"service-v1"}});
        validate(&profile, &config).unwrap();
        assert!(validate(&json!("readOnly"), &config).is_err());
        assert!(check_integration(&json!({"validation":config})).is_err());
        for (field, value) in [
            ("AG_HEAD", "a".repeat(39)),
            ("AG_HEAD", "A".repeat(40)),
            ("AG_TEST_INVENTORY", "0".repeat(63)),
            ("AG_TEST_CONTEXT", "service-v2".into()),
            ("AG_TEST_GROUPS", "api,api".into()),
            ("AG_TEST_GROUPS", "api,".into()),
            ("AG_TEST_GROUPS", "a".repeat(33)),
            ("AG_TEST_GROUPS", "API".into()),
            ("PATH", ".".into()),
        ] {
            let mut changed = config.clone();
            changed["environment"][field] = json!(value);
            assert!(validate(&profile, &changed).is_err(), "{field}={value}");
        }
        for (key, value) in [
            ("resolveEnvironment", json!(false)),
            ("cwd", json!("subdir")),
            ("argv", json!([COMMAND, "--extra"])),
            ("disposableOutputs", json!([])),
        ] {
            let mut changed = config.clone();
            changed[key] = value;
            assert!(validate(&profile, &changed).is_err(), "{key}");
        }
    }

    #[test]
    fn probe_allows_only_a_head_and_requires_resolution_for_references() {
        let profile = json!("developer");
        let mut probe =
            json!({"argv":[COMMAND,"probe"],"environment":{"AG_HEAD":"{{inputs.head}}"}});
        assert!(validate(&profile, &probe).is_err());
        probe["resolveEnvironment"] = json!(true);
        validate(&profile, &probe).unwrap();
        probe["environment"]["AG_TEST_GROUPS"] = json!("api");
        assert!(validate(&profile, &probe).is_err());
        let policy = resources(None);
        assert_eq!(policy["workspace"], "readOnly");
        assert_eq!(policy["credentials"], json!([]));
        assert_eq!(policy["network"], "loopback");
        assert!(policy["imageSdkSha256"].is_null());
    }
}
