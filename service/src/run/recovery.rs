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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::{
        Attempt,
        external::{External, Kind},
    };

    fn fixture(failure: Option<Failure>, rule: Value) -> Run {
        let mut run = Run::start(1, "fixture".into(), 0, 1);
        run.snapshot = Some(crate::workflow::Snapshot {
            source: agent_graph_api::Source {
                project: None,
                file: "retry.workflow.json".into(),
            },
            definition: json!({"steps":[{"id":"wait","recovery":rule},{"id":"report"}]}),
            revision: String::new(),
            inputs: json!({}),
            files: Default::default(),
            children: Default::default(),
        });
        let attempt = &mut run.steps[0].attempts[0];
        attempt.external = Some(External {
            failure,
            ..External::new(Kind::Read)
        });
        attempt.finished_at = Some(100);
        run
    }

    #[test]
    fn uncertain_outcomes_and_auth_pause_without_replaying_the_operation() {
        for (failure, category, active, agent) in [
            (Failure::Unknown, "unknown", true, false),
            (Failure::Unsupported, "sessionUnavailable", true, false),
            (Failure::Unsupported, "sessionUnavailable", true, true),
            (Failure::Authentication, "authentication", false, false),
        ] {
            let mut run = fixture(Some(failure), json!({}));
            if agent {
                run.snapshot.as_mut().unwrap().definition["steps"][0]["agent"] = json!({});
            }
            let mut events = vec![];
            assert!(!run.fail_step("network", "detail".into(), 100, &mut events));
            assert!(run.status == Status::Paused);
            assert!(!run.waiting_for_retry());
            let attempt = &run.steps[0].attempts[0];
            assert_eq!(attempt.finished_at.is_none(), active);
            assert_eq!(attempt.status == Status::Paused, active);
            assert_eq!(events[0]["kind"], "interventionRequired");
            assert_eq!(events[0]["recovery"]["category"], category);
            assert_eq!(
                events[0]["recovery"]["nextAction"]
                    .as_str()
                    .unwrap()
                    .contains("fresh session"),
                agent
            );
        }
    }

    #[test]
    fn backoff_counts_only_matching_failures_and_caps_at_one_day() {
        for (prior, seconds) in [(0, 30000), (1, 60000), (2, 86400)] {
            let mut run = fixture(
                Some(if prior == 0 {
                    Failure::Absent
                } else {
                    Failure::Network
                }),
                json!({"network":{"delaySeconds":30000}}),
            );
            for i in 0..=prior {
                let mut past = Attempt::new(i + 1, 0);
                past.recovery = Some(json!({"category":if i==0 {"rateLimit"}else{"network"}}));
                run.steps[0].attempts.insert(i, past);
            }
            let mut events = vec![];
            assert!(!run.fail_step("unknown", "detail".into(), 100, &mut events));
            assert_eq!(run.retry_at, Some(100 + seconds * 1000));
            assert_eq!(events[0]["recovery"]["retryAt"], 100 + seconds * 1000);
        }
    }

    #[test]
    fn retry_waits_for_both_provider_reset_and_local_delay() {
        for (reset_at, expected) in [(500, 1100), (5000, 5000)] {
            let failure = Failure::RateLimit { reset_at };
            let mut run = fixture(Some(failure), json!({}));
            let mut events = vec![];
            assert!(!run.fail_step("unknown", "limited".into(), 100, &mut events));
            assert_eq!(run.retry_at, Some(expected));
            assert_eq!(events[0]["recovery"]["resetAt"], reset_at);
            assert_eq!(events[0]["kind"], "retryScheduled");
            let mut exhausted = fixture(Some(failure), json!({"rateLimit":{"maxRetries":0}}));
            assert!(!exhausted.fail_step("unknown", "limited".into(), 100, &mut events));
            assert!(exhausted.status == Status::Failed);
            assert_eq!(exhausted.finished_at, Some(100));
            assert_eq!(exhausted.retry_at, None);
        }
    }

    #[test]
    fn malformed_results_are_discarded_before_retry_or_fallback() {
        for failure in [None, Some(Failure::InvalidOutput)] {
            for limit in [0, 1] {
                let mut run = fixture(
                    failure,
                    json!({"invalidOutput":{"maxRetries":limit,"fallback":"report"}}),
                );
                run.steps[0].attempts[0].outputs = Some(json!({"unsafe":true}));
                let mut events = vec![];
                assert_eq!(
                    run.fail_step("invalidOutput", "bad".into(), 100, &mut events),
                    limit == 0
                );
                assert!(run.steps[0].attempts[0].outputs.is_none());
                assert_eq!(run.current, usize::from(limit == 0));
                assert_eq!(
                    events.last().unwrap()["kind"],
                    if limit == 0 {
                        "routed"
                    } else {
                        "retryScheduled"
                    }
                );
            }
        }
    }

    #[test]
    fn interrupted_work_stops_for_inspection_instead_of_replaying() {
        let mut run = fixture(Some(Failure::Interrupted), json!({}));
        let mut events = vec![];
        assert!(!run.fail_step("network", "worker stopped".into(), 100, &mut events));
        assert!(run.status == Status::Failed);
        assert_eq!(run.finished_at, Some(100));
        assert_eq!(run.retry_at, None);
        assert_eq!(events[0]["recovery"]["category"], "interrupted");
        assert!(
            events[0]["recovery"]["nextAction"]
                .as_str()
                .unwrap()
                .contains("retained Workspace")
        );
    }

    #[test]
    fn refused_write_cannot_use_network_retry_budget() {
        let mut run = fixture(Some(Failure::Refused { status: 403 }), json!({}));
        let mut events = vec![];
        assert!(!run.fail_step("network", "refused".into(), 100, &mut events));
        assert!(run.status == Status::Failed);
        assert_eq!(events[0]["recovery"]["category"], "refused");
        assert_eq!(run.retry_at, None);
    }

    #[test]
    fn isolated_command_delay_is_fixed_and_exhaustion_routes_to_the_enclosing_loop() {
        let mut run = fixture(
            None,
            json!({"execution":{"maxRetries":1,"delaySeconds":3,"fallback":"loop"}}),
        );
        let mut events = vec![];
        assert!(!run.fail_step("execution", "exit 1".into(), 100, &mut events));
        assert_eq!(run.retry_at.take(), Some(3100));
        run.steps[0].attempts.push(Attempt::new(2, 3100));
        assert!(run.fail_step("execution", "exit 1".into(), 3200, &mut events));
        assert!(run.repeat);
        assert_eq!(events.last().unwrap()["to"], "loop");
        assert_eq!(run.retry_at, None);
    }
}
