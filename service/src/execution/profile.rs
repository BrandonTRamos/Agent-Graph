use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};

const READ: &[&str] = &["sh", "cat", "sleep", "ls", "grep", "wc", "env", "git"];
const BUILD: &[&str] = &[
    "gcc",
    "as",
    "ld",
    "make",
    "rm",
    "mkdir",
    "cp",
    "mv",
    "touch",
    "setsid",
    "flock",
    "/usr/libexec/gcc/x86_64-linux-gnu/13/cc1",
    "/usr/libexec/gcc/x86_64-linux-gnu/13/collect2",
];
const SIMPLE: &[&str] = &["cat", "sleep", "ls", "grep", "wc", "mkdir", "cp", "touch"];

pub(crate) fn resources(profile: &Value) -> Result<Value> {
    match profile.as_str() {
        Some("developer" | "readOnly") => {
            let developer = profile == "developer";
            let mut tools = READ.to_vec();
            if developer {
                tools.extend_from_slice(BUILD)
            }
            Ok(
                json!({"workspace":if developer{"write"}else{"readOnly"},"tools":tools,
                "subprocesses":true,"network":false,"credentials":[],"scratch":"/tmp"}),
            )
        }
        Some("fullAccess") => Ok(
            json!({"workspace":"write","tools":"unrestricted","subprocesses":true,"network":true,"credentials":"Host access"}),
        ),
        Some("maintainer") => bail!(
            "Host cannot enforce Maintainer. A scoped delivery broker is required for pushes and pull requests."
        ),
        Some("deployment") => bail!(
            "Host cannot enforce Deployment. Configure a scoped deployment broker before accessing infrastructure."
        ),
        None if profile.is_object() => {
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
