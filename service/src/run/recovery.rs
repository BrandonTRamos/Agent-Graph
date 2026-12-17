//! A retry waits on the current invocation. History on the failed Attempt is
//! immutable, even after the timer has fired or a fresh gate has been requested.
use super::{Run, Status, external::Failure};
use serde_json::{Value, json};

impl Run {
    pub(super) fn waiting_for_retry(&self) -> bool {
        self.retry_at.is_some()
            || self.steps[self.current]
                .iterations
                .last()
                .is_some_and(Self::waiting_for_retry)
    }

    /// Return true only when the scheduler should continue down a fallback.
    pub(super) fn fail_step(
        &mut self,
        category: &str,
        reason: String,
        at: i64,
        events: &mut Vec<Value>,
    ) -> bool {
        let def = &self.snapshot.as_ref().unwrap().definition["steps"][self.current];
        let step = &self.steps[self.current];
        let operation = step.attempts.last().unwrap().external.as_ref();
        let failure = operation
            .and_then(|op| op.failure)
            .or_else(|| step.parallel.as_ref()?.failure());
        let (category, reset_at, default_limit) = match failure {
            Some(Failure::Interrupted) => ("interrupted", None, 0),
            Some(Failure::InvalidOutput) => ("invalidOutput", None, 1),
            Some(Failure::Unsupported) => ("sessionUnavailable", None, 0),
            Some(Failure::Unknown) => ("unknown", None, 0),
            Some(Failure::Refused { .. }) => ("refused", None, 0),
            Some(Failure::Absent) => ("network", None, 3),
            Some(Failure::Authentication) => ("authentication", None, 0),
            None if operation.is_some() && category == "invalidOutput" => {
                ("invalidOutput", None, 1)
            }
            Some(Failure::Network) => ("network", None, 3),
            Some(Failure::RateLimit { reset_at }) => ("rateLimit", Some(reset_at), 3),
            None => (category, None, 0),
        };
        let rule = &def["recovery"][category];
        let limit = rule["maxRetries"].as_u64().unwrap_or(default_limit);
        let mut event = self.event("failed", at);
        let step = &mut self.steps[self.current];
        let prior = step
            .attempts
            .iter()
            .filter(|a| {
                a.recovery
                    .as_ref()
                    .is_some_and(|r| r["category"] == category)
            })
            .count() as u64;
        let attempt = step.attempts.last_mut().unwrap();
        attempt.status = Status::Failed;
        attempt.error = Some(reason.clone());
        let mut recovery = json!({"category":category,"maxRetries":limit});
        if let Some(reset_at) = reset_at {
            recovery["resetAt"] = json!(reset_at);
        }
        let fallback = rule["fallback"].as_str();
        if category == "invalidOutput" {
            attempt.outputs = None;
        }
        if matches!(category, "unknown" | "sessionUnavailable") {
            attempt.status = Status::Paused;
            attempt.finished_at = None;
            self.status = Status::Paused;
            event["kind"] = json!("interventionRequired");
            recovery["nextAction"] = if category == "sessionUnavailable"
                && def.get("agent").is_some()
            {
                json!(
                    "The provider process stopped. Inspect the Workspace and retry in a fresh session or cancel"
                )
            } else if category == "sessionUnavailable" {
                json!("Inspect the session. Resume to try reattaching or cancel")
            } else {
                json!("Inspect the remote outcome. Resume to verify again or cancel")
            };
        } else if category == "authentication" {
            self.status = Status::Paused;
            event["kind"] = json!("interventionRequired");
            recovery["nextAction"] = json!("Sign in again, then resume from the desktop");
        } else if prior < limit {
            let delay = rule["delaySeconds"].as_f64().unwrap_or(1.) as i64;
            let delay = if category == "network" {
                (delay << prior.min(17)).min(86400)
            } else {
                delay
            };
            let retry_at = at.saturating_add(delay * 1000).max(reset_at.unwrap_or(0));
            self.retry_at = Some(retry_at);
            recovery["retryAt"] = json!(retry_at);
            recovery["nextAction"] = json!(match category {
                "network" => "Retry after network backoff",
                "rateLimit" => "Wait for the provider rate limit to reset",
                "invalidOutput" => "Request a corrected result",
                _ => "Retry the isolated Command after the configured delay",
            });
            event["kind"] = json!("retryScheduled");
        } else if let Some(to) = fallback {
            recovery["fallback"] = json!(to);
            recovery["nextAction"] = json!(format!("Continue to {to}"));
            event["kind"] = json!("stepFailed");
        } else {
            recovery["nextAction"] = if category == "rateLimit" {
                json!("Retry manually after the provider reset")
            } else if matches!(category, "timeout" | "interrupted") {
                json!("Inspect partial output and the retained Workspace before retrying")
            } else {
                json!("Inspect the failure before retrying")
            };
            self.status = Status::Failed;
            self.finished_at = Some(at);
        }
        event["error"] = json!(reason);
        event["recovery"] = recovery.clone();
        attempt.recovery = Some(recovery);
        events.push(event);
        if self.retry_at.is_none()
            && let Some(to) = fallback
        {
            let mut route = self.event("routed", at);
            route["to"] = json!(to);
            route["reason"] = json!(category);
            events.push(route);
            match self.steps.iter().position(|s| s.id == to) {
                Some(index) => self.current = index,
                None => self.repeat = true,
            }
            return true;
        }
        false
    }
}
