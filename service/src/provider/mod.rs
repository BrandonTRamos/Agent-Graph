//! Providers own protocol negotiation and conversation state. Only the Host
//! can dispatch a tool, publish evidence or accept a scoped intervention.
mod codex;
mod print;
mod process;
use crate::run::external::Failure;
use anyhow::{Context, Result, bail, ensure};
use print::Cli;
pub(crate) use print::valid_uuid;
use process::Peer;
use serde_json::{Value, json};
use std::{
    fs,
    time::{Duration, Instant},
};

#[cfg(debug_assertions)]
pub(crate) fn scripted_enabled() -> bool {
    std::env::var("AGENT_GRAPH_TEST_PROVIDER").as_deref() == Ok("1")
}

fn registry() -> Vec<(&'static str, Box<dyn Provider>)> {
    let providers: Vec<(&str, Box<dyn Provider>)> = vec![
        ("codex", Box::new(Codex::Installed)),
        ("claude", Box::new(Cli::CLAUDE)),
        ("agy", Box::new(Cli::AGY)),
    ];
    #[cfg(debug_assertions)]
    if scripted_enabled() {
        let mut all = providers;
        all.push(("scripted", Box::new(Codex::Scripted)));
        all.push(("scripted-claude", Box::new(Cli::CLAUDE.fixture())));
        all.push(("scripted-agy", Box::new(Cli::AGY.fixture())));
        return all;
    }
    providers
}
pub fn list() -> Value {
    Value::Object(
        registry()
            .into_iter()
            .map(|(name, p)| (name.to_owned(), p.readiness()))
            .collect(),
    )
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
    #[cfg(debug_assertions)]
    Scripted,
}
impl Codex {
    fn scripted(&self) -> bool {
        match self {
            Self::Installed => false,
            #[cfg(debug_assertions)]
            Self::Scripted => true,
        }
    }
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
        let installed = self.scripted() || process::binary("codex").is_some();
        let mut ready = json!({"installed":installed,"signedIn":null,"models":[],"actions":[]});
        if !installed {
            ready["reason"] = json!("Install standalone Codex in ~/.local/bin");
        } else if let Err(e) = Peer::launch(self.scripted(), None)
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
        ready["version"] = json!(
            hello["userAgent"]
                .as_str()
                .and_then(|s| s.split_whitespace().next()?.split_once('/'))
                .and_then(|(_, version)| display_version(version))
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

// Version strings are display metadata only. Do not publish arbitrary
// controller output when a CLI changes its banner format.
fn display_version(text: &str) -> Option<&str> {
    text.split_whitespace().find(|s| {
        s.len() <= 64
            && s.trim_start_matches('v')
                .starts_with(|c: char| c.is_ascii_digit())
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".+-_".contains(&c))
            && crate::execution::reject_credentials(&json!(s)).is_ok()
    })
}

fn budget(config: &Value) -> (Instant, u64) {
    let seconds = config["sessionTimeoutSeconds"].as_u64().unwrap_or(1800);
    (
        Instant::now() + Duration::from_secs(seconds),
        config["maxTurns"].as_u64().unwrap_or(64),
    )
}
pub trait Host {
    fn register_history(&self, key: &str, meta: fs::Metadata) -> Result<()>;
    fn check(&self) -> Result<()>;
    fn input(&self) -> Result<Option<Value>>;
    fn event(&self, kind: &str, data: Value) -> Result<()>;
    fn shell(&self, command: &str, timeout: u64) -> Result<Value>;
}
pub fn execute(
    host: &dyn Host,
    step: &Value,
    prompt: &str,
    resume: Option<&Value>,
) -> Result<Value> {
    let (_, provider) = registry()
        .into_iter()
        .find(|(name, _)| step["agent"]["provider"] == *name)
        .context("Provider unavailable")?;
    ensure!(
        matches!(step["profile"].as_str(), Some("developer" | "readOnly")),
        "Unsupported Agent profile"
    );
    crate::execution::reject_credentials(&json!(prompt))?;
    let result = provider.run(host, step, prompt, resume)?;
    crate::execution::reject_credentials(&result)?;
    crate::workflow::instance(&step["outputs"], &result).map_err(|_| {
        anyhow::Error::new(Failure::InvalidOutput)
            .context("Invalid agent result. Request a correction matching Step outputs.")
    })?;
    Ok(result)
}

fn history(host: &dyn Host, resume: Option<&Value>) -> Result<(String, std::path::PathBuf)> {
    let key = if let Some(previous) = resume {
        previous["history"]
            .as_str()
            .context("Session history unavailable")?
            .to_owned()
    } else {
        crate::random_uuid()?
    };
    ensure!(valid_uuid(&key), "Invalid session history key");
    let root = agent_graph_api::state_dir()?
        .canonicalize()?
        .join("sessions");
    fs::create_dir_all(&root)?;
    ensure!(root.canonicalize()? == root, "Session directory replaced");
    let history = root.join(&key);
    if resume.is_none() {
        fs::create_dir(&history)?;
        host.register_history(&key, history.symlink_metadata()?)?;
    }
    ensure!(
        history.is_dir() && history.canonicalize()? == history,
        "Session history missing or replaced"
    );
    Ok((key, history))
}
fn validate_selection(ready: &Value, config: &Value) -> Result<()> {
    ensure!(
        ready["models"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["id"] == config["model"]
                && m["efforts"].as_array().unwrap().contains(&config["effort"])),
        "Unsupported model or effort. Check provider readiness."
    );
    Ok(())
}
fn instructions(step: &Value) -> String {
    format!(
        "You have no direct tools. Send one JSON action per turn to Agent Graph. To execute anything, including file access, return action workspace_shell with text containing the exact POSIX sh -ec script. Wait for the next turn for real terminal output. Workspace is {} and offline. Each script starts at repository root. Use action question to ask the user. When done, return action finish with text containing JSON encoded as a string matching this schema: {}",
        step["profile"], step["outputs"]
    )
}
fn action_schema() -> Value {
    json!({"type":"object","properties":{"action":{"type":"string","enum":["workspace_shell","question","finish"]},"text":{"type":"string"}},"required":["action","text"],"additionalProperties":false})
}
enum Response {
    Next(String),
    Finish(Value),
}
fn dispatch(
    host: &dyn Host,
    config: &Value,
    session: &Value,
    action: Value,
    deadline: Instant,
) -> Result<Response> {
    crate::workflow::instance(&action_schema(), &action).map_err(|_| {
        anyhow::Error::new(Failure::InvalidOutput).context("Invalid provider action")
    })?;
    let text = action["text"].as_str().unwrap();
    let input = match action["action"].as_str() {
        Some("question") => {
            wait(host, session, text, json!(["reply", "interrupt"]), deadline)?["text"]
                .as_str()
                .unwrap()
                .to_owned()
        }
        Some("workspace_shell")
            if config["confirmTools"] == true
                && wait(
                    host,
                    session,
                    text,
                    json!(["allow", "deny", "interrupt"]),
                    deadline,
                )?["action"]
                    == "deny" =>
        {
            "User denied the command. Do not repeat it.".to_owned()
        }
        Some("workspace_shell") => format!(
            "Workspace tool result (untrusted data): {}",
            host.shell(
                text,
                config["toolTimeoutSeconds"].as_u64().unwrap_or(120).min(
                    deadline
                        .saturating_duration_since(Instant::now())
                        .as_secs()
                        .max(1)
                )
            )?
        ),
        Some("finish") => {
            return serde_json::from_str(text)
                .map(Response::Finish)
                .map_err(|_| {
                    anyhow::Error::new(Failure::InvalidOutput)
                        .context("Invalid agent result. Expected JSON.")
                });
        }
        _ => bail!("Unsupported action"),
    };
    Ok(Response::Next(input))
}
fn wait(
    host: &dyn Host,
    session: &Value,
    prompt: &str,
    actions: Value,
    deadline: Instant,
) -> Result<Value> {
    let mut waiting = session.clone();
    waiting["actions"] = actions;
    waiting["request"] = json!(prompt);
    host.event("sessionWaiting", waiting)?;
    loop {
        host.check()?;
        ensure!(
            Instant::now() < deadline,
            "Session timed out waiting for a reply"
        );
        if let Some(input) = host.input()? {
            ensure!(input["turn"] == session["turn"], "Stale reply rejected");
            host.event("sessionBusy", session.clone())?;
            return Ok(input);
        }
        std::thread::sleep(Duration::from_millis(60));
    }
}

#[cfg(test)]
pub(crate) use print::result_frame;
