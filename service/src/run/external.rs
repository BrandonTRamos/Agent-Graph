//! The worker returns typed failures. Never infer a retryable failure from
//! command output, a prompt, or text in an upstream error.
use super::{Run, deployment::Completion};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Kind {
    Command,
    LocalSession,
    Journal,
    Read,
    Write,
    Session,
}
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Action {
    Execute,
    Verify,
    Reattach,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct External {
    pub kind: Kind,
    pub action: Action,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure: Option<Failure>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy)]
#[serde(
    tag = "failure",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum Failure {
    Interrupted,
    Unknown,
    InvalidOutput,
    Unsupported,
    Absent,
    Refused { status: u16 },
    Authentication,
    Network,
    RateLimit { reset_at: i64 },
}
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidOutput => "Missing, stale or malformed result. Return valid output for the requested revision.",
            Self::Unsupported => {
                "The provider cannot safely reattach this session. Inspect outstanding activity."
            }
            Self::Interrupted => "Step interrupted. Inspect the retained Workspace before retrying.",
            Self::Unknown => "Outcome unknown. Inspect the external system before resuming.",
            Self::Refused{status:200}=>"GitHub rejected the push. Check branch rules and permissions before retrying.",
            Self::Refused{status}=>return write!(f,"GitHub refused this write (HTTP {status}). Check permissions and requirements before retrying."),
            Self::Absent => "Verification confirmed that the write did not occur.",
            Self::Authentication => "Authentication failed. Sign in again.",
            Self::Network => "Network request failed",
            Self::RateLimit { .. } => "Provider rate limit reached",
        })
    }
}
impl std::error::Error for Failure {}

impl External {
    pub(super) const fn new(kind: Kind) -> Self {
        Self {
            kind,
            action: Action::Execute,
            failure: None,
        }
    }

    pub(super) fn plan(def: &Value) -> Option<Self> {
        // The sandboxed provider process dies with the service. Resuming saved
        // conversation history would start a new turn, not attach this one.
        use crate::workflow::StepKind;
        match StepKind::of(def) {
            StepKind::Agent => return Some(Self::new(Kind::LocalSession)),
            StepKind::Github => {
                return Some(Self::new(
                    if crate::github::GithubAction::parse(&def["github"])
                        .is_ok_and(|a| a.read_only())
                    {
                        Kind::Read
                    } else {
                        Kind::Journal
                    },
                ));
            }
            StepKind::Command => return Some(Self::new(Kind::Command)),
            _ => {}
        }
        #[cfg(debug_assertions)]
        if def.get("result").is_some()
            && def.get("prompt").is_some()
            && std::env::var_os("AGENT_GRAPH_TEST_ADAPTER").is_some()
        {
            let kind =
                serde_json::from_value(Value::String(std::env::var("AGENT_GRAPH_TEST_KIND").ok()?))
                    .ok()?;
            return Some(Self::new(kind));
        }
        None
    }
    // Only a definitive refusal guarantees a write was never accepted.
    // Even an invalid success response may represent an applied mutation.
    pub(super) fn outcome(
        &self,
        result: Result<Completion>,
        schema: &Value,
    ) -> Option<Result<Completion>> {
        if matches!(result, Ok(Completion::DeploymentFailed)) {
            return Some(result);
        }
        let failure = result
            .as_ref()
            .err()
            .and_then(|e| e.downcast_ref::<Failure>());
        if matches!(
            self.kind,
            Kind::Command | Kind::Read | Kind::Journal | Kind::LocalSession
        ) {
            return Some(result);
        }
        if self.kind == Kind::Session {
            return match (self.action, failure) {
                (_, _) if result.is_ok() => Some(result),
                (_, Some(Failure::InvalidOutput)) => Some(result),
                (Action::Execute, Some(Failure::Authentication | Failure::RateLimit { .. })) => {
                    Some(result)
                }
                (Action::Execute, _) => None,
                _ => Some(Err(Failure::Unsupported.into())),
            };
        }
        if result
            .as_ref()
            .is_ok_and(|v| matches!(v,Completion::Output(output) if crate::workflow::instance(schema,output).is_ok()))
        {
            return Some(result);
        }
        match (self.action, failure) {
            (Action::Execute, Some(Failure::Authentication | Failure::RateLimit { .. }))
            | (Action::Verify, Some(Failure::Absent)) => Some(result),
            (Action::Execute, _) => None,
            (Action::Verify | Action::Reattach, _) => Some(Err(Failure::Unknown.into())),
        }
    }
    pub(super) fn execute(&self, run: &Run, prompt: Option<&str>) -> Result<Value> {
        #[cfg(debug_assertions)]
        if let Some(path) = std::env::var_os("AGENT_GRAPH_TEST_ADAPTER") {
            use std::{
                io::{Read, Write},
                os::unix::net::UnixStream,
                time::Duration,
            };
            let mut socket = UnixStream::connect(path)?;
            let timeout = Some(Duration::from_secs(10));
            socket.set_read_timeout(timeout)?;
            socket.set_write_timeout(timeout)?;
            let mut req = run.work_event("operation", crate::now());
            req["prompt"] = serde_json::json!(prompt);
            req["action"] = serde_json::json!(self.action);
            req["key"] = Value::from(run.operation_key());
            writeln!(socket, "{req}")?;
            let reply: Value = serde_json::from_reader(socket.take(1 << 20))?;
            if reply.get("failure").is_some() {
                return Err(serde_json::from_value::<Failure>(reply)?.into());
            }
            crate::execution::reject_credentials(&reply)?;
            return Ok(reply["outputs"].clone());
        }
        let _ = (run, prompt);
        anyhow::bail!("Adapter unavailable")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ambiguous_write_requires_verification_even_after_a_malformed_success() {
        let mut write = External::new(Kind::Write);
        let schema = json!({"type":"integer"});
        let malformed = || Ok(Completion::Output(json!("invalid")));
        assert!(write.outcome(malformed(), &schema).is_none());
        assert!(
            write
                .outcome(Err(Failure::Network.into()), &schema)
                .is_none()
        );
        assert!(
            write
                .outcome(Err(Failure::Absent.into()), &schema)
                .is_none()
        );
        write.action = Action::Verify;
        for result in [malformed(), Err(Failure::Network.into())] {
            let err = write.outcome(result, &schema).unwrap().err().unwrap();
            assert!(matches!(
                err.downcast_ref::<Failure>(),
                Some(Failure::Unknown)
            ));
        }
        let absent = write
            .outcome(Err(Failure::Absent.into()), &schema)
            .unwrap()
            .err()
            .unwrap();
        assert!(matches!(
            absent.downcast_ref::<Failure>(),
            Some(Failure::Absent)
        ));
        assert!(
            matches!(write.outcome(Ok(Completion::Output(json!(7))),&schema),Some(Ok(Completion::Output(n))) if n==7)
        );
    }

    #[test]
    fn session_transport_failures_reattach_once_but_refusals_do_not() {
        let mut session = External::new(Kind::Session);
        let classify = |op: &External, failure: Failure| {
            op.outcome(Err(failure.into()), &Value::Null)
                .map(|result| result.err().unwrap().downcast::<Failure>().unwrap())
        };
        assert!(classify(&session, Failure::Network).is_none());
        assert!(matches!(
            classify(&session, Failure::Authentication),
            Some(Failure::Authentication)
        ));
        assert!(matches!(
            classify(&session, Failure::RateLimit { reset_at: 100 }),
            Some(Failure::RateLimit { reset_at: 100 })
        ));
        session.action = Action::Reattach;
        assert!(matches!(
            classify(&session, Failure::Network),
            Some(Failure::Unsupported)
        ));
        assert!(matches!(
            classify(&session, Failure::InvalidOutput),
            Some(Failure::InvalidOutput)
        ));
    }
}
