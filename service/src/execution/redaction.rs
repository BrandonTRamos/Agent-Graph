use anyhow::{Result, ensure};
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

static KEY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!("(?i){}", agent_graph_api::SECRET_KEY)).unwrap());
static CREDENTIAL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&agent_graph_api::credential_pattern(false)).unwrap());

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

// A terminal event can contain several lines. Mask an unfinished assignment
// and its next nonblank line before the event is checked as a single string.
// Keep the pending value across pipe reads, independently for each stream.
static VALUE_PENDING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r#"(?i)(?:(?:{})["']?\s*[:=]\s*["']?|bearer|basic)\s*$"#,
        agent_graph_api::SECRET_KEY
    ))
    .unwrap()
});

#[derive(Default)]
pub(super) struct Filter {
    private_key: bool,
    value_pending: bool,
}

impl Filter {
    // Called with complete lines only (or the final fragment at EOF), so
    // splitting a credential between pipe writes cannot reveal a prefix.
    pub fn clean(&mut self, bytes: &[u8]) -> String {
        let mut out = String::new();
        for line in String::from_utf8_lossy(bytes).split_inclusive('\n') {
            self.private_key |= line.contains("-----BEGIN") && line.contains("PRIVATE KEY-----");
            let continuation = self.value_pending;
            if !line.trim().is_empty() {
                self.value_pending = VALUE_PENDING.is_match(line);
            }
            if self.private_key || continuation || self.value_pending || CREDENTIAL.is_match(line) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn multiline_source_can_be_recorded_as_a_terminal_event() {
        let source =
            b"...run,\n  authorization:\n    run.authorization?.pending &&\n    allowed,\n";
        let text = Filter::default().clean(source);
        assert!(text.contains("...run,") && text.contains("allowed,"));
        reject_credentials(&json!({"stdout": text})).unwrap();
    }

    #[test]
    fn multiline_secrets_are_filtered_even_across_reads() {
        for prefix in ["authorization:", "API_KEY =", "Bearer", "Basic"] {
            let mut filter = Filter::default();
            let mut text = filter.clean(format!("{prefix}\n").as_bytes());
            text.push_str(&filter.clean(b"  \n"));
            text.push_str(&filter.clean(b"  syntheticSecret1234\nordinary output\n"));
            assert!(!text.contains("syntheticSecret"));
            assert!(text.contains("ordinary output"));
            reject_credentials(&json!({"stderr": text})).unwrap();
        }
        assert!(reject_credentials(&json!("authorization:\n  syntheticSecret1234")).is_err());
    }
}
