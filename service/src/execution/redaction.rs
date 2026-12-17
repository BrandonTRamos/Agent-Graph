use anyhow::{Result, ensure};
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

static KEY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)token|password|secret|api[_-]?key|authorization|credential|private[_-]?key|access[_-]?key|cookie").unwrap()
});
static CREDENTIAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?ix)
    (?:bearer|basic)\s+[^\s"']+
    | (?:token|password|secret|api[_-]?key|authorization|credential|private[_-]?key|access[_-]?key|cookie)["']?\s*[:=]\s*["']?[^\s"';]+
    | (?:gh[pousr]_|github_pat_|sk-|xox[baprs]-)[a-z0-9_-]{8,}
    | (?:AKIA|ASIA)[A-Z0-9]{16}
    | ://[^/\s]+:[^/\s]+@
    | -----BEGIN\s+.*PRIVATE\s+KEY-----
"#).unwrap()
});

// Reject credential-bearing literals before validation errors, approval diffs,
// immutable snapshots or file saves can reproduce them.
pub(crate) fn reject_credentials(value: &Value) -> Result<()> {
    let safe = match value {
        Value::String(text) => !CREDENTIAL.is_match(text),
        Value::Object(map) => map
            .iter()
            .all(|(k, v)| (!KEY.is_match(k) || !v.is_string()) && reject_credentials(v).is_ok()),
        Value::Array(items) => items.iter().all(|v| reject_credentials(v).is_ok()),
        _ => true,
    };
    ensure!(
        safe,
        "Credential detected. Remove secrets from Workflow files, commands and inputs."
    );
    Ok(())
}

#[derive(Default)]
pub(super) struct Filter {
    private_key: bool,
}

impl Filter {
    // Called with complete lines only (or the final fragment at EOF), so
    // splitting a credential between pipe writes cannot reveal a prefix.
    pub fn clean(&mut self, bytes: &[u8]) -> String {
        let mut out = String::new();
        for line in String::from_utf8_lossy(bytes).split_inclusive('\n') {
            self.private_key |= line.contains("-----BEGIN") && line.contains("PRIVATE KEY-----");
            if self.private_key || CREDENTIAL.is_match(line) {
                out.push_str("[Redacted]");
                if line.ends_with('\n') {
                    out.push('\n')
                }
            } else {
                out.push_str(line)
            }
            if line.contains("-----END") && line.contains("PRIVATE KEY-----") {
                self.private_key = false
            }
        }
        out
    }
}
