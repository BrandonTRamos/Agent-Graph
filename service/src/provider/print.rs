//! Claude Code and Antigravity print one stream per turn. Never expose their
//! raw protocol, stderr, authentication metadata or native tools to clients.
use super::*;
use process::stream;
use std::{
    fs::File,
    io::{Read, Seek},
    os::fd::AsRawFd,
    path::{Path, PathBuf},
    process::Child,
};

#[derive(Clone, Copy)]
pub(super) struct Cli {
    pub name: &'static str,
    auth: &'static str,
    scripted: bool,
    history_path: &'static str,
    args: &'static [&'static str],
    request: fn(String) -> Value,
    parse: fn(&Value) -> Result<Event<'_>>,
    claude_oauth: bool,
}

impl Cli {
    pub const CLAUDE: Self = Self {
        name: "claude",
        history_path: "/home/.claude/projects",
        args: CLAUDE_ARGS,
        parse: claude_event,
        claude_oauth: true,
        request: |content| json!({"type":"user","message":{"role":"user","content":content}}),
        auth: ".claude/.credentials.json",
        scripted: false,
    };
    pub const AGY: Self = Self {
        name: "agy",
        history_path: "/home/.gemini/antigravity-cli/conversations",
        args: AGY_ARGS,
        parse: agy_event,
        claude_oauth: false,
        request: |content| json!({"event":"user","message":{"content":content}}),
        auth: ".gemini/antigravity-cli/antigravity-oauth-token",
        scripted: false,
    };
    #[cfg(debug_assertions)]
    pub fn fixture(self) -> Self {
        Self {
            scripted: true,
            ..self
        }
    }

    fn credential(&self) -> Result<File> {
        let path = PathBuf::from(std::env::var_os("HOME").context("Missing HOME")?).join(self.auth);
        ensure!(
            path.is_absolute() && path.is_file() && path.canonicalize()? == path,
            "Missing file sign-in"
        );
        let mut data: Value = serde_json::from_reader(File::open(path)?.take(1024 * 1024))?;
        if self.claude_oauth {
            let oauth = data["claudeAiOauth"].take();
            ensure!(
                oauth["expiresAt"].as_u64().is_some_and(|ms| ms
                    > std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis() as u64),
                "Expired sign-in"
            );
            data = json!({"claudeAiOauth":oauth});
        }
        // The Claude credential store can also contain unrelated MCP keys.
        // Pass only subscription data, on an anonymous file, never argv/env.
        let mut file = tempfile::tempfile()?;
        serde_json::to_writer(&mut file, &data)?;
        file.rewind()?;
        Ok(file)
    }

    fn command(&self, args: &[&str], auth: Option<&File>, history: Option<&Path>) -> Result<Child> {
        let (mut cmd, filter) = process::isolated()?;
        if self.scripted {
            #[cfg(debug_assertions)]
            {
                if std::env::var("AGENT_GRAPH_TEST_SIGNED_OUT").as_deref() == Ok(self.name) {
                    cmd.args(["--setenv", "SIGNED_OUT", "1"]);
                }
                process::fixture(&mut cmd, include_str!("../../tests/print_provider.py"));
                cmd.arg(self.name);
            }
            #[cfg(not(debug_assertions))]
            anyhow::bail!("Provider unavailable");
        } else {
            let cli = process::binary(self.name).context("Install provider CLI")?;
            cmd.arg("--ro-bind").arg(cli).arg("/cli");
            for path in [
                "/lib64/ld-linux-x86-64.so.2",
                "/lib/x86_64-linux-gnu/libresolv.so.2",
                "/lib/x86_64-linux-gnu/libpthread.so.0",
                "/lib/x86_64-linux-gnu/libm.so.6",
                "/lib/x86_64-linux-gnu/libdl.so.2",
                "/lib/x86_64-linux-gnu/librt.so.1",
                "/lib/x86_64-linux-gnu/libc.so.6",
            ] {
                cmd.args(["--ro-bind", path, path]);
            }
            if let Some(file) = auth {
                cmd.args([
                    "--share-net",
                    "--ro-bind-data",
                    &file.as_raw_fd().to_string(),
                    &format!("/home/{}", self.auth),
                ]);
                for path in ["/etc/resolv.conf", "/etc/ssl/certs/ca-certificates.crt"] {
                    cmd.args(["--ro-bind", path, path]);
                }
            }
            if let Some(path) = history {
                cmd.arg("--bind").arg(path).arg(self.history_path);
            }
            cmd.args([
                "--setenv",
                "USER",
                "agent",
                "--remount-ro",
                "/",
                "--",
                "/cli",
            ]);
        }
        cmd.args(args);
        process::spawn(cmd, &filter, auth)
    }

    fn discover(&self, ready: &mut Value, check: &dyn Fn() -> Result<()>) -> Result<Option<File>> {
        // A probe consumes the anonymous credential descriptor in bubblewrap.
        // Rewind it only after that process has exited.
        let probe =
            |args: &[&str], auth: Option<&File>, input: Option<Value>| -> Result<(bool, String)> {
                let mut text = String::new();
                let ok = stream(
                    self.command(args, auth, None)?,
                    input,
                    Instant::now() + Duration::from_secs(15),
                    check,
                    |line| {
                        ensure!(
                            text.len() + line.len() <= 4 * 1024 * 1024,
                            "Provider discovery too large"
                        );
                        text.push_str(line);
                        Ok(())
                    },
                )?;
                if let Some(file) = auth {
                    (&*file).rewind()?;
                }
                Ok((ok, text))
            };
        if let Ok((true, banner)) = probe(&["--version"], None, None) {
            ready["version"] = json!(display_version(&banner));
        }
        check()?;
        let login = format!(
            "Sign in to {} again on this Host. File sign-in missing or expired.",
            self.name
        );
        ready["signedIn"] = json!(false);
        let auth = (!self.scripted)
            .then(|| self.credential())
            .transpose()
            .map_err(|_| anyhow::Error::new(Failure::Authentication).context(login.clone()))?;
        let file = auth.as_ref();
        let mut models = Vec::new();
        if self.claude_oauth {
            let (ok, status) = probe(&["auth", "status", "--json"], file, None)?;
            let status: Value = serde_json::from_str(&status).unwrap_or_default();
            if !ok
                || status["loggedIn"] != true
                || status["authMethod"] != "claude.ai"
                || status["apiProvider"] != "firstParty"
            {
                return Err(Failure::Authentication).context(login);
            }
            ready["signedIn"] = json!(true);
            let (ok, stream) = probe(
                CLAUDE_ARGS,
                file,
                Some(
                    json!({"type":"control_request","request_id":"catalog","request":{"subtype":"initialize"}}),
                ),
            )?;
            ensure!(ok, "Claude initialization failed");
            for line in stream.lines() {
                let frame: Value =
                    serde_json::from_str(line).context("Malformed Claude initialization")?;
                if frame["type"] != "control_response"
                    || frame["response"]["request_id"] != "catalog"
                {
                    continue;
                }
                for m in frame["response"]["response"]["models"]
                    .as_array()
                    .context("Missing Claude models")?
                {
                    if let Some(id) = m["resolvedModel"].as_str().filter(|s| valid_id(s)) {
                        let efforts: Vec<_> = m["supportedEffortLevels"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_str)
                            .filter(|s| effort(s))
                            .collect();
                        if !efforts.is_empty() && !models.iter().any(|v: &Value| v["id"] == id) {
                            models.push(json!({"id":id,"efforts":efforts}));
                        }
                    }
                }
            }
        } else {
            if !probe(&["login", "--status"], file, None)?.0 {
                return Err(Failure::Authentication).context(login);
            }
            let (ok, list) = probe(&["models"], file, None)?;
            ensure!(ok, "Antigravity model discovery failed. Check sign-in.");
            ready["signedIn"] = json!(true);
            for line in list.lines() {
                if let Some((id, _)) = line.split_once('\t')
                    && let Some((_, level)) = id.rsplit_once('-')
                    && valid_id(id)
                    && effort(level)
                {
                    models.push(json!({"id":id,"efforts":[level]}));
                }
            }
        }
        ensure!(
            !models.is_empty(),
            "No verified model and effort pairs. Check subscription and CLI version."
        );
        ready["models"] = json!(models);
        ready["profiles"] = json!(["readOnly", "developer"]);
        ready["actions"] = json!(["resume", "reply", "allow", "deny", "interrupt"]);
        Ok(auth)
    }
}

const CLAUDE_ARGS: &[&str] = &[
    "-p",
    "--verbose",
    "--restricted",
    "--tools",
    "",
    "--strict-mcp-config",
    "--permission-prompts",
    "none",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
];
fn valid_id(id: &str) -> bool {
    (1..=96).contains(&id.len())
        && crate::execution::reject_credentials(&json!(id)).is_ok()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
}
fn effort(s: &str) -> bool {
    matches!(s, "low" | "medium" | "high" | "xhigh" | "max")
}

impl Provider for Cli {
    fn readiness(&self) -> Value {
        let installed = self.scripted || process::binary(self.name).is_some();
        let mut ready = json!({
            "installed":installed,"signedIn":null,"models":[],"actions":[],
            "limitations":"No mid-turn redirect. Reply to questions or interrupt. Workspace tools run through the Host."
        });
        if !installed {
            ready["reason"] = json!(format!("Install standalone {} in ~/.local/bin", self.name));
        } else if let Err(e) = self.discover(&mut ready, &|| Ok(())) {
            ready["reason"] = json!(e.to_string());
        }
        ready
    }
    fn run(
        &self,
        host: &dyn Host,
        step: &Value,
        prompt: &str,
        resume: Option<&Value>,
    ) -> Result<Value> {
        let config = &step["agent"];
        let mut ready = json!({});
        let auth = self.discover(&mut ready, &|| host.check())?;
        validate_selection(&ready, config)?;
        let (key, history) = history(host, resume)?;
        let mut id = resume
            .map(|r| {
                r["id"]
                    .as_str()
                    .context("Missing session ID")
                    .map(str::to_owned)
            })
            .transpose()?;
        let (deadline, turns) = budget(config);
        let mut input = prompt.to_owned();
        let schema = action_schema().to_string();
        for turn in 1..=turns {
            host.check()?;
            let mut args = self.args.to_vec();
            args.extend([
                "--model",
                config["model"].as_str().unwrap(),
                "--effort",
                config["effort"].as_str().unwrap(),
                "--json-schema",
                &schema,
            ]);
            if let Some(id) = &id {
                args.extend(["--resume", id]);
            }
            let content = format!("{}\n\nTask or follow-up:\n{}", instructions(step), input);
            let request = (self.request)(content);
            if let Some(file) = auth.as_ref() {
                (&*file).rewind()?;
            }
            let child = self.command(&args, auth.as_ref(), Some(&history))?;
            let mut session = json!({
                "actions":["interrupt"],"history":key,"turn":crate::random_uuid()?,
                "provider":config["provider"],"model":config["model"],
                "effort":config["effort"],"version":ready["version"]
            });
            let mut result = None;
            let mut activity = false;
            let ok = stream(child, Some(request), deadline, &|| host.check(), |line| {
                let frame: Value = serde_json::from_str(line)
                    .map_err(|_| anyhow::anyhow!("Invalid provider stream"))?;
                let event = (self.parse)(&frame)?;
                match event {
                    Event::Start(actual, init) => {
                        ensure!(
                            session["id"].is_null()
                                && valid_uuid(actual)
                                && id.as_deref().is_none_or(|expected| expected == actual),
                            "Provider changed session"
                        );
                        ensure!(
                            config["model"] == init["model"],
                            "Model substitution refused"
                        );
                        ensure!(
                            init.get("effort")
                                .is_none_or(|level| *level == config["effort"]),
                            "Effort substitution refused"
                        );
                        id = Some(actual.to_owned());
                        session["id"] = json!(actual);
                        host.event("sessionStarted", session.clone())?;
                    }
                    Event::Activity(actual, message) => {
                        ensure!(
                            message
                                .get("model")
                                .is_none_or(|model| *model == config["model"]),
                            "Model substitution refused"
                        );
                        ensure!(session["id"] == actual, "Invalid activity session");
                        if activity {
                            return Ok(());
                        }
                        activity = true;
                        host.event(
                            "agentMessage",
                            json!({"provider":self.name,"turnNumber":turn,"text":format!("{} · Turn {turn} of {turns} · Receiving structured response",self.name)}),
                        )?;
                    }
                    Event::Result(actual, action) => {
                        ensure!(
                            session["id"] == actual && result.is_none(),
                            "Invalid provider result session"
                        );
                        result = Some(action.clone());
                    }
                    _ => {}
                }
                Ok(())
            })?;
            host.check()?;
            ensure!(
                ok,
                "Provider failed. Check CLI sign-in, quota and isolation support."
            );
            let action = result.context("Invalid agent result. Missing structured output.")?;
            host.event("sessionBusy", session.clone())?;
            match dispatch(host, config, &session, action, deadline)? {
                Response::Next(next) => input = next,
                Response::Finish(result) => return Ok(result),
            }
        }
        bail!("Agent reached the {turns} turn limit. Inspect the Workspace.")
    }
}

const AGY_ARGS: &[&str] = &[
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--disable-slash-commands",
    "--sandbox",
    "--settings",
    r#"{"allowNonWorkspaceAccess":false,"permissions":{"deny":["read_file(*)","write_file(*)","command(*)","read_url(*)","execute_url(*)","download_url(*)","mcp(*)"]}}"#,
];

pub(crate) fn valid_uuid(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}

enum Event<'a> {
    Start(&'a str, &'a Value),
    Activity(&'a str, &'a Value),
    Result(&'a str, &'a Value),
    Ignore,
}
fn rate_limit(reset: &Value) -> anyhow::Error {
    let now = crate::now();
    let reset_at = reset
        .as_i64()
        .and_then(|s| s.checked_mul(1000))
        .filter(|at| crate::valid_reset(*at, now))
        .unwrap_or_else(|| now.saturating_add(60_000));
    Failure::RateLimit { reset_at }.into()
}

fn provider_error(frame: &Value) -> anyhow::Error {
    // Only machine-readable refusals can trigger recovery. Human messages
    // and model output may contain arbitrary text, including error names.
    let error = &frame["error"];
    match error.as_str().or_else(|| error["code"].as_str()) {
        Some(
            "authentication_failed"
            | "authentication_error"
            | "unauthorized"
            | "invalid_grant"
            | "UNAUTHENTICATED",
        ) => Failure::Authentication.into(),
        Some("rate_limit" | "rate_limit_error" | "RESOURCE_EXHAUSTED") => {
            rate_limit(&frame["resetsAt"])
        }
        _ => anyhow::anyhow!("Provider turn failed. Check sign-in and model availability."),
    }
}
fn claude_event(f: &Value) -> Result<Event<'_>> {
    let id = || {
        f["session_id"]
            .as_str()
            .context("Missing Claude session ID")
    };
    match f["type"].as_str() {
        Some("system") if f["subtype"] == "init" => {
            ensure!(
                f["tools"]
                    .as_array()
                    .is_some_and(|tools| tools.iter().all(|t| t == "StructuredOutput"))
                    && f["mcp_servers"] == json!([]),
                "Native Claude tools enabled"
            );
            Ok(Event::Start(id()?, f))
        }
        Some("rate_limit_event") if f["rate_limit_info"]["status"] == "rejected" => {
            Err(rate_limit(&f["rate_limit_info"]["resetsAt"]))
        }
        Some("assistant") => {
            if f["error"].is_string() {
                return Err(provider_error(f));
            }
            for item in f["message"]["content"]
                .as_array()
                .context("Malformed Claude message")?
            {
                ensure!(
                    item["type"] != "tool_use" || item["name"] == "StructuredOutput",
                    "Native Claude tool denied"
                );
            }
            Ok(Event::Activity(id()?, &f["message"]))
        }
        Some("control_request") => bail!("Native Claude request denied"),
        Some("result") if f["subtype"] == "success" && f["is_error"] == false => {
            Ok(Event::Result(id()?, &f["structured_output"]))
        }
        Some("result" | "error") => Err(provider_error(f)),
        Some(_) => Ok(Event::Ignore),
        None => bail!("Invalid Claude stream"),
    }
}
fn agy_event(f: &Value) -> Result<Event<'_>> {
    match f["event"].as_str() {
        Some("init") => {
            ensure!(
                f["init"]["permission_mode"] == "request-review",
                "Antigravity permission mode not confirmed"
            );
            Ok(Event::Start(
                f["conversation_id"]
                    .as_str()
                    .context("Missing Antigravity session ID")?,
                &f["init"],
            ))
        }
        Some("step_update") => {
            let step = &f["step_update"];
            ensure!(
                step["step_type"] != "tool" && step.get("subagent_info").is_none(),
                "Native Antigravity tool denied"
            );
            if step["step_type"] == "agent_response" {
                Ok(Event::Activity(
                    step["conversation_id"]
                        .as_str()
                        .context("Missing activity session")?,
                    step,
                ))
            } else {
                Ok(Event::Ignore)
            }
        }
        Some("result") if f["result"]["status"] == "SUCCESS" => Ok(Event::Result(
            f["result"]["conversation_id"]
                .as_str()
                .context("Missing Antigravity session ID")?,
            &f["result"]["structured_output"],
        )),
        Some("result") => Err(provider_error(&f["result"])),
        Some("error") => Err(provider_error(f)),
        _ => bail!("Invalid Antigravity stream"),
    }
}

#[cfg(test)]
pub(crate) fn result_frame(frame: &Value) -> bool {
    match claude_event(frame) {
        Ok(Event::Result(_, value)) => {
            crate::workflow::instance(&super::action_schema(), value).is_ok()
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_init_requires_tool_and_server_restrictions_together() {
        let init = json!({"type":"system","subtype":"init","session_id":"s",
            "tools":["StructuredOutput"],"mcp_servers":[]});
        assert!(matches!(claude_event(&init), Ok(Event::Start("s", _))));
        for (key, value) in [
            ("tools", json!(["StructuredOutput", "Bash"])),
            ("tools", Value::Null),
            ("mcp_servers", json!([{"name":"extra"}])),
            ("mcp_servers", Value::Null),
        ] {
            let mut unsafe_init = init.clone();
            unsafe_init[key] = value;
            assert!(claude_event(&unsafe_init).is_err(), "{unsafe_init}");
        }
    }

    #[test]
    fn claude_checks_every_content_block_for_native_tools() {
        let mut frame = json!({"type":"assistant","session_id":"s","message":{"content":[
            {"type":"text","text":"working"},
            {"type":"tool_use","name":"StructuredOutput"}
        ]}});
        assert!(matches!(claude_event(&frame), Ok(Event::Activity("s", _))));
        frame["message"]["content"]
            .as_array_mut()
            .unwrap()
            .push(json!({"type":"tool_use","name":"Read"}));
        assert!(claude_event(&frame).is_err());
    }

    #[test]
    fn antigravity_rejects_tools_and_subagents_even_on_response_updates() {
        let mut frame = json!({"event":"step_update","step_update":{
            "step_type":"agent_response","conversation_id":"s"
        }});
        assert!(matches!(agy_event(&frame), Ok(Event::Activity("s", _))));
        frame["step_update"]["subagent_info"] = json!({});
        assert!(agy_event(&frame).is_err());
        frame["step_update"] = json!({"step_type":"tool","conversation_id":"s"});
        assert!(agy_event(&frame).is_err());
    }

    #[test]
    fn only_machine_readable_errors_trigger_provider_recovery() {
        for frame in [
            json!({"error":"authentication_error"}),
            json!({"error":{"code":"UNAUTHENTICATED"}}),
        ] {
            assert!(matches!(
                provider_error(&frame).downcast_ref::<Failure>(),
                Some(Failure::Authentication)
            ));
        }
        let limited = json!({"error":{"code":"RESOURCE_EXHAUSTED"}});
        assert!(matches!(
            provider_error(&limited).downcast_ref::<Failure>(),
            Some(Failure::RateLimit { .. })
        ));
        let prose =
            json!({"error":{"message":"authentication_error"},"message":"rate_limit_error"});
        let error = provider_error(&prose);
        assert!(error.downcast_ref::<Failure>().is_none());
        assert!(!error.to_string().contains("authentication_error"));
    }

    #[test]
    fn contradictory_claude_result_flags_cannot_release_output() {
        let mut frame = json!({"type":"result","session_id":"s","subtype":"success",
            "is_error":false,"structured_output":{"ok":true}});
        assert!(
            matches!(claude_event(&frame), Ok(Event::Result("s", output)) if output == &json!({"ok":true}))
        );
        frame["is_error"] = json!(true);
        assert!(claude_event(&frame).is_err());
        frame["is_error"] = json!(false);
        frame["subtype"] = json!("error_during_execution");
        assert!(claude_event(&frame).is_err());
    }
}
