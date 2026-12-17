//! Providers own protocol negotiation and conversation state. Only the Host
//! can dispatch a tool, publish evidence or accept a scoped intervention.
mod codex;
mod process;
use crate::run::external::Failure;
use anyhow::{Context, Result, ensure};
use process::Peer;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

fn scripted_enabled() -> bool {
    cfg!(debug_assertions) && std::env::var("AGENT_GRAPH_TEST_PROVIDER").as_deref() == Ok("1")
}
pub fn list() -> Value {
    let mut providers = json!({"codex":Codex::Installed.readiness()});
    if scripted_enabled() {
        providers["scripted"] = Codex::Scripted.readiness();
    }
    providers
}
trait Provider {
    fn run(
        &self,
        host: &dyn Host,
        step: &Value,
        prompt: &str,
        resume: Option<&Value>,
    ) -> Result<Value>;
    fn readiness(&self) -> Value;
}
#[derive(PartialEq)]
enum Codex {
    Installed,
    Scripted,
}
impl Provider for Codex {
    fn run(
        &self,
        host: &dyn Host,
        step: &Value,
        prompt: &str,
        resume: Option<&Value>,
    ) -> Result<Value> {
        self.turn(host, step, prompt, resume)
    }
    fn readiness(&self) -> Value {
        let installed = *self == Codex::Scripted || process::binary().is_some();
        let mut ready = json!({"installed":installed,"signedIn":null,"models":[],"actions":[]});
        if !installed {
            ready["reason"] = json!("Install standalone Codex 0.178.0 in ~/.local/bin");
        } else if let Err(e) = Peer::launch(*self == Codex::Scripted, None)
            .and_then(|mut peer| peer.discover(&mut ready, || Ok(())))
        {
            ready["reason"] = json!(e.to_string());
        }
        ready
    }
}
impl Peer {
    fn call(
        &mut self,
        method: &str,
        params: Value,
        mut tick: impl FnMut() -> Result<()>,
    ) -> Result<Value> {
        let id = self.request(method, params)?;
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            tick()?;
            ensure!(
                Instant::now() < deadline,
                "Provider timed out during {method}"
            );
            let Some(frame) = self.read()? else { continue };
            ensure!(
                frame["method"] != "model/rerouted",
                "Model substitution refused"
            );
            ensure!(
                frame.get("id").is_none() || frame.get("method").is_none(),
                "Native provider request denied"
            );
            if frame["id"] == id && frame.get("method").is_none() {
                return frame.get("result").cloned().with_context(|| {
                    format!("Codex rejected {method}. Check sign-in and CLI support.")
                });
            }
        }
    }
    fn discover(&mut self, ready: &mut Value, mut tick: impl FnMut() -> Result<()>) -> Result<()> {
        let hello=self.call("initialize",json!({"clientInfo":{"name":"agent_graph","version":"1"},"capabilities":{"experimentalApi":true}}),&mut tick)?;
        let version = hello["userAgent"]
            .as_str()
            .and_then(|s| s.split_whitespace().next()?.split_once('/'))
            .context("Unknown Codex protocol")?
            .1;
        ready["version"] = json!(version);
        ensure!(
            version == "0.178.0",
            "Unsupported Codex version. Install standalone 0.178.0."
        );
        self.send(json!({"method":"initialized"}))?;
        let account = self.call("account/read", json!({"refreshToken":false}), &mut tick)?;
        ready["signedIn"] = json!(account["account"]["type"] == "chatgpt");
        if ready["signedIn"] != true {
            return Err(Failure::Authentication)
                .context("Sign in to Codex with ChatGPT on this Host");
        }
        let mut cursor = Value::Null;
        let mut models = vec![];
        for _ in 0..20 {
            let page = self.call("model/list", json!({"cursor":cursor}), &mut tick)?;
            for m in page["data"].as_array().context("Missing Codex catalog")? {
                let efforts: Vec<_> = m["supportedReasoningEfforts"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|e| e["reasoningEffort"].as_str())
                    .collect();
                if m["model"].is_string() && !efforts.is_empty() {
                    models.push(json!({"id":m["model"],"efforts":efforts}));
                }
            }
            cursor = page["nextCursor"].clone();
            if cursor.is_null() {
                break;
            }
        }
        ensure!(
            cursor.is_null() && !models.is_empty(),
            "Cannot discover Codex models"
        );
        ready["models"] = json!(models);
        ready["actions"] = json!(["resume", "redirect", "reply", "allow", "deny", "interrupt"]);
        ready["profiles"] = json!(["readOnly", "developer"]);
        Ok(())
    }
}

pub trait Host {
    fn check(&self) -> Result<()>;
    fn input(&self) -> Result<Option<Value>>;
    fn event(&self, kind: &str, data: Value) -> Result<()>;
    fn shell(&self, command: &str) -> Result<Value>;
}
pub fn execute(
    host: &dyn Host,
    step: &Value,
    prompt: &str,
    resume: Option<&Value>,
) -> Result<Value> {
    let provider: &dyn Provider = match step["agent"]["provider"].as_str() {
        Some("codex") => &Codex::Installed,
        Some("scripted") if scripted_enabled() => &Codex::Scripted,
        _ => anyhow::bail!("Provider unavailable"),
    };
    ensure!(
        matches!(step["profile"].as_str(), Some("developer" | "readOnly")),
        "Unsupported Agent profile"
    );
    crate::execution::public_data(&json!(prompt))?;
    let result = provider.run(host, step, prompt, resume)?;
    crate::execution::public_data(&result)?;
    crate::workflow::instance(&step["outputs"], &result).map_err(|_| {
        anyhow::Error::new(Failure::InvalidOutput)
            .context("Invalid agent result. Request a correction matching Step outputs.")
    })?;
    Ok(result)
}
