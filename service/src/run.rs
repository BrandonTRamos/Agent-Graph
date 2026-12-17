use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub id: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<crate::workspace::Workspace>,
    coordinator: String,
    started_at: i64,
    pub finished_at: Option<i64>,
    pub status: Status,
    seconds: u32,
    pub remaining_effects: Option<Vec<String>>,
    steps: Vec<Step>,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Running,
    Paused,
    Cancelled,
    Failed,
    Succeeded,
}

#[derive(Serialize, Deserialize)]
struct Step {
    id: String,
    host: String,
    attempts: Vec<Attempt>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Attempt {
    number: usize,
    started_at: i64,
    due_at: i64,
    finished_at: Option<i64>,
    status: Status,
    output: Option<String>,
}

impl Run {
    pub fn start(id: i64, host: String, at: i64, seconds: u32) -> Self {
        Self {
            id,
            workspace: None,
            remaining_effects: None,
            coordinator: host.clone(),
            started_at: at,
            finished_at: None,
            seconds,
            status: Status::Running,
            steps: vec![
                Step {
                    id: "wait".into(),
                    host: host.clone(),
                    attempts: vec![Attempt {
                        number: 1,
                        started_at: at,
                        due_at: at + i64::from(seconds) * 1000,
                        status: Status::Running,
                        finished_at: None,
                        output: None,
                    }],
                },
                Step {
                    id: "report".into(),
                    host,
                    attempts: vec![],
                },
            ],
        }
    }

    pub fn due(&self) -> Option<i64> {
        let attempt = self.steps[0].attempts.last()?;
        (attempt.status == Status::Running).then_some(attempt.due_at)
    }

    pub fn event(&self, kind: &str, at: i64) -> Value {
        let mut event = json!({"kind":kind,"at":at,"runId":self.id,"stepId":self.steps[0].id,"attempt":self.steps[0].attempts.len()});
        if let Some(ws) = &self.workspace {
            event["project"] = json!(ws.project);
        }
        event
    }

    pub fn complete_wait(&mut self, at: i64) -> Vec<Value> {
        let attempt = self.steps[0].attempts.last_mut().unwrap();
        attempt.status = Status::Succeeded;
        attempt.finished_at = Some(at);
        attempt.output = Some(format!("Waited {} s", self.seconds));
        let mut events = vec![self.event("stepSucceeded", at)];
        self.advance(at, &mut events);
        events
    }

    fn advance(&mut self, at: i64, events: &mut Vec<Value>) {
        if self.status != Status::Running || self.due().is_some() {
            return;
        }
        self.status = Status::Succeeded;
        self.finished_at = Some(at);
        self.steps[1].attempts.push(Attempt {
            number: 1,
            started_at: at,
            due_at: at,
            finished_at: Some(at),
            status: Status::Succeeded,
            output: Some("Wait complete".into()),
        });
        events.push(
            json!({"kind":"succeeded","at":at,"runId":self.id,"stepId":"report","attempt":1}),
        );
    }

    pub fn intervene(&mut self, op: super::Operation, at: i64) -> Result<Vec<Value>, &'static str> {
        use super::Operation;
        let kind = match op {
            Operation::Pause { .. } if self.status == Status::Running => {
                self.status = Status::Paused;
                "paused"
            }
            Operation::Resume { .. } if self.status == Status::Paused => {
                self.status = Status::Running;
                "resumed"
            }
            Operation::Cancel { .. } if matches!(self.status, Status::Running | Status::Paused) => {
                self.status = Status::Cancelled;
                self.finished_at = Some(at);
                self.remaining_effects = Some(
                    self.workspace
                        .iter()
                        .map(|ws| format!("Workspace retained at {}", ws.path.display()))
                        .collect(),
                );
                let attempt = self.steps[0].attempts.last_mut().unwrap();
                if attempt.status == Status::Running {
                    attempt.status = Status::Cancelled;
                    attempt.finished_at = Some(at);
                }
                "cancelled"
            }
            Operation::Retry { .. } if self.status == Status::Cancelled => {
                self.status = Status::Running;
                self.remaining_effects = None;
                self.finished_at = None;
                let attempts = &mut self.steps[0].attempts;
                if attempts.last().unwrap().status == Status::Cancelled {
                    attempts.push(Attempt {
                        number: attempts.len() + 1,
                        started_at: at,
                        due_at: at + i64::from(self.seconds) * 1000,
                        status: Status::Running,
                        finished_at: None,
                        output: None,
                    });
                }
                "retried"
            }
            _ => return Err("Action unavailable for this Run status"),
        };
        let mut event = self.event(kind, at);
        event["actor"] = json!("local user");
        if let Some(effects) = &self.remaining_effects {
            event["remainingEffects"] = json!(effects);
        }
        let mut events = vec![event];
        self.advance(at, &mut events);
        Ok(events)
    }
}
