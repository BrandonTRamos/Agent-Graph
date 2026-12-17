use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};

const READ: &[&str] = &["sh", "cat", "sleep", "ls", "grep", "wc", "env", "git"];
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExecutionProfile {
    Developer,
    ReadOnly,
    FullAccess,
    Maintainer,
    Deployment,
    Custom,
    Unknown,
}
impl From<&Value> for ExecutionProfile {
    fn from(v: &Value) -> Self {
        match v.as_str() {
            Some("developer") => Self::Developer,
            Some("readOnly") => Self::ReadOnly,
            Some("fullAccess") => Self::FullAccess,
            Some("maintainer") => Self::Maintainer,
            Some("deployment") => Self::Deployment,
            None if v.is_object() => Self::Custom,
            _ => Self::Unknown,
        }
    }
}

// Only the Host selects audited bundles. No Workflow-controlled paths or mounts.
fn developer_tools() -> Result<Vec<&'static str>> {
    let mut tools = vec!["rm", "mkdir", "cp", "mv", "touch", "setsid", "flock"];
    let selected = std::env::var("AGENT_GRAPH_DEVELOPER_TOOLS").unwrap_or_else(|_| {
        ["gcc", "make"]
            .into_iter()
            .filter(|name| std::path::Path::new("/usr/bin").join(name).is_file())
            .collect::<Vec<_>>()
            .join(",")
    });
    for name in selected.split(',') {
        match name {
            "" => (),
            "gcc" => tools.extend(["gcc", "as", "ld"]),
            "make" => tools.push("make"),
            "python3" => tools.push("python3"),
            "sed" => tools.push("sed"),
            "node" => tools.push("node"),
            "sdk" => tools.push("sdk"),
            _ => bail!("Unsupported Host Developer tool bundle"),
        }
    }
    Ok(tools)
}
const SIMPLE: &[&str] = &["cat", "sleep", "ls", "grep", "wc", "mkdir", "cp", "touch"];

pub(crate) fn resources(profile: &Value) -> Result<Value> {
    use ExecutionProfile::*;
    match ExecutionProfile::from(profile) {
        Developer | ReadOnly => {
            let developer = profile == "developer";
            let mut tools = READ.to_vec();
            if developer {
                tools.extend(developer_tools()?)
            }
            Ok(
                json!({"workspace":if developer{"write"}else{"readOnly"},"tools":tools,
                "subprocesses":true,"network":false,"credentials":[],"scratch":"/tmp"}),
            )
        }
        FullAccess => Ok(
            json!({"workspace":"write","tools":"unrestricted","subprocesses":true,"network":true,"credentials":"Host access"}),
        ),
        Maintainer => bail!(
            "Host cannot enforce Maintainer. A scoped delivery broker is required for pushes and pull requests."
        ),
        Deployment => bail!(
            "Host cannot enforce Deployment. Configure a scoped deployment broker before accessing infrastructure."
        ),
        Custom => {
            ensure!(
                profile["network"] == false
                    && profile["credentials"] == json!([])
                    && profile["subprocesses"] == false
                    && profile["tools"].as_array().is_some_and(|t| t
                        .iter()
                        .all(|name| SIMPLE.contains(&name.as_str().unwrap_or("")))),
                "Host cannot enforce this custom profile. Select offline, no credentials, no subprocesses and only cat, sleep, ls, grep, wc, mkdir, cp or touch."
            );
            Ok(profile.clone())
        }
        _ => bail!("Host cannot enforce unknown profile"),
    }
}
