// Concurrent local Subworkflow work uses one durable batch claim. Project a
// private invocation path for each worker. Checkpoints always reload the
// canonical tree and mutate only the addressed Attempt, never save a projection.
use super::{Branch, Focus};
use crate::{
    Service, Store, now,
    run::{Attempt, Run, Status, deployment::Completion, dispatch},
    workflow::StepKind,
};
use anyhow::{Context, Result, ensure};

impl Branch {
    pub(super) fn leaf(&mut self) -> &mut Attempt {
        self.steps[self.current]
            .iterations
            .last_mut()
            .unwrap()
            .active_attempt_mut()
            .unwrap()
    }
}

impl Run {
    pub(super) fn in_parallel(&self) -> bool {
        let step = &self.steps[self.current];
        step.parallel.is_some() || step.iterations.last().is_some_and(Self::in_parallel)
    }
    pub(in crate::run) fn worker_index(&self) -> Option<usize> {
        let step = &self.steps[self.current];
        if let Some(batch) = &step.parallel
            && !batch.workers.is_empty()
        {
            return Some(batch.focus.as_ref()?.index);
        }
        step.iterations.last()?.worker_index()
    }
    pub(in crate::run) fn worker_attempt(&mut self, view: &Run) -> Result<&mut Attempt> {
        if let Some(i) = view.worker_index() {
            let batch = self.batch_mut()?;
            ensure!(
                batch.workers.iter().any(|f| f.index == i),
                "Branch no longer active"
            );
            return Ok(batch.branches[i].leaf());
        }
        self.active_attempt_mut().context("Missing active Attempt")
    }
    fn project_worker(&mut self, f: &Focus) -> Result<()> {
        let mut step = &mut self.steps[self.current];
        while !step.iterations.is_empty() {
            let child = step.iterations.last_mut().unwrap();
            step = &mut child.steps[child.current];
        }
        let batch = step.parallel.as_mut().context("Missing batch")?;
        ensure!(
            batch
                .workers
                .iter()
                .any(|job| job.index == f.index && job.key == f.key),
            "Inactive branch"
        );
        let branch = &mut batch.branches[f.index];
        batch.focus = Some(Focus {
            index: f.index,
            key: f.key.clone(),
        });
        step.iterations = std::mem::take(&mut branch.steps[branch.current].iterations);
        Ok(())
    }
}

impl Service {
    pub(super) fn execute_calls(&self, id: i64, jobs: &[Focus]) -> Result<()> {
        std::thread::scope(|scope| {
            let mut handles = Vec::new();
            for job in jobs {
                handles.push(
                    std::thread::Builder::new()
                        .spawn_scoped(scope, move || self.execute_call(id, job))?,
                );
            }
            for h in handles {
                h.join()
                    .map_err(|_| anyhow::anyhow!("Branch worker stopped"))??;
            }
            Ok(())
        })
    }
    fn execute_call(&self, id: i64, job: &Focus) -> Result<()> {
        let mut view = self.store.lock().unwrap().load_run(id)?;
        ensure!(view.status == Status::Running, "Batch stopped");
        view.project_worker(job)?;
        let (_, step, _) = view.pending_work().context("Missing branch work")?;
        let kind = StepKind::of(step);
        let label = match kind {
            StepKind::Command => "commandFinished",
            StepKind::Agent => "sessionFinished",
            StepKind::Review => "reviewFinished",
            _ => anyhow::bail!("Unsupported concurrent operation"),
        };
        let result = self.execute_view(view);
        let mut store = self.store.lock().unwrap();
        let mut current = store.load_run(id)?;
        ensure!(
            matches!(current.status, Status::Paused | Status::Running),
            "Batch cancelled"
        );
        let mut view = store.load_run(id)?;
        view.project_worker(job)?;
        let mut event = view.work_event(label, now());
        let attempt = current.worker_attempt(&view)?;
        let error = match &result {
            Ok(Completion::Output(out)) if kind == StepKind::Command => {
                dispatch::command_failure(out)
            }
            _ => None,
        };
        dispatch::record_result(attempt, kind, result, error, &mut event);
        let tx = store.transaction()?;
        Store::save(&tx, &current, vec![event])?;
        tx.commit()?;
        self.changes.send_replace(());
        Ok(())
    }
}
