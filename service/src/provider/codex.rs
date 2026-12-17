use super::*;

impl Codex {
    pub(super) fn turn(
        &self,
        host: &dyn Host,
        step: &Value,
        prompt: &str,
        resume: Option<&Value>,
    ) -> Result<Value> {
        let config = &step["agent"];
        let (key, history) = history(resume)?;
        let mut peer = Peer::launch(*self == Codex::Scripted, Some(&history))?;
        let mut ready = json!({});
        peer.discover(&mut ready, || host.check())?;
        validate_selection(&ready, config)?;
        let instructions = instructions(step);
        let mut params = json!({
            "cwd":"/tmp", "model":config["model"], "sandbox":"read-only",
            "approvalPolicy":"never","config":{"model_reasoning_effort":config["effort"]},
            "developerInstructions":instructions
        });
        let method = if let Some(previous) = resume {
            params["threadId"] = previous["id"].clone();
            params["excludeTurns"] = json!(true);
            "thread/resume"
        } else {
            params["allowProviderModelFallback"] = json!(false);
            params["environments"] = json!([]);
            "thread/start"
        };
        let thread = peer.call(method, params, || host.check())?;
        let id = thread["thread"]["id"]
            .as_str()
            .context("Missing session ID")?;
        ensure!(
            resume.is_none_or(|r| r["id"] == id)
                && thread["model"] == config["model"]
                && thread["reasoningEffort"] == config["effort"]
                && thread["sandbox"]["type"] == "readOnly"
                && thread["approvalPolicy"] == "never",
            "Codex did not confirm the selected session, model, effort or restrictions"
        );
        let schema = action_schema();
        let deadline = Instant::now() + Duration::from_secs(1800);
        let mut reset_at = None;
        let mut input = prompt.to_string();
        for _ in 0..64 {
            host.check()?;
            let request = json!({
                "threadId":id,"environments":[],"input":[{"type":"text","text":input}],
                "model":config["model"],"effort":config["effort"],"outputSchema":schema
            });
            let started = peer.call("turn/start", request, || host.check())?;
            let turn = started["turn"]["id"].as_str().context("Missing turn ID")?;
            let mut session = json!({"actions":["redirect","interrupt"],"id":id,"history":key,"turn":turn,"provider":config["provider"],"model":config["model"],"effort":config["effort"],"version":ready["version"]});
            host.event("sessionStarted", session.clone())?;
            let mut steering = None;
            let mut answer = None;
            loop {
                host.check()?;
                ensure!(
                    Instant::now() < deadline,
                    "Agent timed out. Inspect Workspace before retrying."
                );
                if let Some(action) = host.input()? {
                    ensure!(
                        action["action"] == "redirect" && action["turn"] == turn,
                        "Stale action rejected"
                    );
                    steering=Some(peer.request("turn/steer",json!({"threadId":id,"expectedTurnId":turn,"input":[{"type":"text","text":action["text"]}]}))?);
                }
                let Some(frame) = peer.read()? else { continue };
                if steering.is_some()
                    && frame["id"].as_u64() == steering
                    && frame.get("method").is_none()
                {
                    ensure!(
                        frame.get("result").is_some(),
                        "Provider rejected redirection"
                    );
                    steering = None;
                    host.event("sessionStarted", session.clone())?;
                    continue;
                }
                let p = &frame["params"];
                ensure!(
                    !(frame.get("id").is_some() && frame.get("method").is_some()),
                    "Native provider tool denied"
                );
                match frame["method"].as_str() {
                    Some("account/rateLimits/updated") => {
                        reset_at = ["primary", "secondary"]
                            .into_iter()
                            .map(|window| &p["rateLimits"][window])
                            .filter(|window| {
                                window["usedPercent"]
                                    .as_i64()
                                    .is_some_and(|used| used >= 100)
                            })
                            .filter_map(|window| window["resetsAt"].as_i64()?.checked_mul(1000))
                            .filter(|at| *at > crate::now() && *at <= 8_640_000_000_000_000)
                            .max();
                    }
                    Some("model/rerouted") => bail!("Model substitution refused"),
                    Some("item/completed")
                        if p["threadId"] == id
                            && p["turnId"] == turn
                            && p["item"]["type"] == "agentMessage" =>
                    {
                        let text = p["item"]["text"]
                            .as_str()
                            .context("Invalid agent message")?;
                        // A structured action can contain another JSON document.
                        // Its escaped representation bypasses line redaction. Only
                        // publish commentary or validated, decoded tool/result data.
                        if p["item"]["phase"] == "commentary" {
                            host.event("agentMessage", json!({"text":text}))?;
                        } else {
                            answer = Some(text.to_owned());
                        }
                    }
                    Some("turn/completed") if p["threadId"] == id && p["turn"]["id"] == turn => {
                        ensure!(
                            steering.is_none(),
                            "Turn finished before redirection was acknowledged"
                        );
                        session["actions"] = json!(["interrupt"]);
                        host.event("sessionBusy", session.clone())?;
                        ensure!(
                            host.input()?.is_none(),
                            "Turn finished before redirection was delivered"
                        );
                        match p["turn"]["error"]["codexErrorInfo"].as_str() {
                            Some("unauthorized") => {
                                return Err(Failure::Authentication).context(
                                    "Sign in to Codex again. Inspect Workspace before retrying.",
                                );
                            }
                            Some(
                                "rateLimitExceeded"
                                | "usageLimitExceeded"
                                | "sessionBudgetExceeded",
                            ) => {
                                return Err(Failure::RateLimit {
                                    reset_at: reset_at.unwrap_or_else(|| crate::now() + 60_000),
                                }
                                .into());
                            }
                            _ => {}
                        }
                        ensure!(
                            p["turn"]["status"] == "completed",
                            "Provider turn failed. Inspect sign-in, rate limits and Workspace before retrying."
                        );
                        let text = answer.ok_or(Failure::InvalidOutput)?;
                        let action: Value = serde_json::from_str(&text).map_err(|_| {
                            anyhow::Error::new(Failure::InvalidOutput)
                                .context("Invalid agent result. Expected JSON.")
                        })?;
                        match dispatch(host, config, &session, action, deadline)? {
                            Response::Next(next) => input = next,
                            Response::Finish(result) => return Ok(result),
                        }
                        break;
                    }
                    _ => {}
                }
            }
        }
        bail!("Agent reached the 64 turn limit. Inspect the Workspace.")
    }
}
