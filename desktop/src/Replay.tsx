import { pausesRun } from "./activity";
import { History } from "lucide-react";
import { restricted } from "./evidence";
import { Time } from "./presentation";
import type { Activity, Attempt, Run, Step } from "./service";

const integrationPhase = new Map([
  ["integrationStarted", "merging"],
  ["resolutionStarted", "resolving"],
  ["validationStarted", "validating"],
  ["validationFinished", "validating"],
  ["integrationPaused", "paused"],
  ["integrationPublishing", "publishing"],
  ["integrated", "integrated"],
]);

// Watch sends the *latest* Run beside an append-only history. Never spread a
// live Run, Step or Attempt into Replay. Even equal timestamps can span several
// decisions. Only the ordered prefix can establish a transition.
export function atEvent(source: Run, events: Activity[]): Run {
  const {
    id,
    title,
    project,
    workflow,
    seconds,
    coordinator,
    startedAt,
    snapshot,
  } = source;
  const run: Run = {
    id,
    title,
    project,
    workflow,
    seconds,
    coordinator,
    startedAt,
    snapshot,
    status: "running",
    finishedAt: null,
    remainingEffects: null,
    steps: source.steps.map(({ id, host, name, next, position }) => ({
      id,
      host,
      name,
      next,
      position,
      attempts: [],
    })),
  };
  const steps = new Map(run.steps.map((s) => [s.id, s]));
  const recordedSteps = new Map(source.steps.map((s) => [s.id, s]));
  // Resume is recorded on the Run even when a nested Attempt was blocked.
  let blocked: Attempt | undefined;
  for (const e of events) {
    if (restricted(e)) continue;
    const step = steps.get(e.stepId);
    if (!step) continue;
    if (pausesRun(e)) run.status = "paused";
    if (e.kind === "resumed" && blocked) {
      blocked.status = "running";
      blocked.error = undefined;
      blocked.recovery = undefined;
      blocked.output = null;
      blocked = undefined;
    }
    if (["approved", "resumed", "retried", "loopExtended"].includes(e.kind)) {
      run.status = "running";
      run.finishedAt = null;
      run.remainingEffects = null;
    }
    if (
      !e.callPath?.length &&
      !e.branchId &&
      ["succeeded", "failed", "cancelled", "rejected"].includes(e.kind)
    ) {
      run.status = e.kind === "rejected" ? "failed" : (e.kind as Run["status"]);
      run.finishedAt = e.at;
      run.remainingEffects = e.remainingEffects ?? null;
    }
    if (
      (e.kind === "started" && snapshot) ||
      [
        "approvalRequested",
        "approved",
        "rejected",
        "paused",
        "resumed",
        "workspaceCleaned",
        "workspaceRecovered",
      ].includes(e.kind)
    )
      continue;
    let parent = run;
    let current = step;
    let recorded = recordedSteps.get(step.id);
    let a = attempt(
      step,
      e.attempt,
      e.at,
      e.callPath?.length || e.kind === "loopEvaluated"
        ? undefined
        : e.iteration,
    );
    for (const call of e.callPath ?? []) {
      const children = (current.iterations ??= []);
      const childSnapshot = parent.snapshot?.children?.[current.id];
      const child: Run = (children[call.iteration - 1] ??= {
        id,
        coordinator,
        startedAt: e.at,
        status: "running",
        finishedAt: null,
        remainingEffects: null,
        snapshot: childSnapshot,
        steps: [],
      });
      recorded = recorded?.iterations?.[call.iteration - 1]?.steps.find(
        (s) => s.id === call.stepId,
      );
      parent = child;
      current = findStep(child.steps, call.stepId, coordinator);
      a = attempt(current, call.attempt, e.at);
    }
    if (e.kind === "callSucceeded") parent.status = "succeeded";
    if (e.kind === "failed") parent.status = "failed";
    if (e.limit) current.limit = e.limit;
    if (e.recovery && !restricted(e.recovery)) a.recovery = e.recovery;
    if (e.kind === "interventionRequired") {
      // Authentication refused the operation. Verification and reattachment
      // instead continue the same Attempt after the user resumes.
      if (a.recovery?.category === "authentication") {
        a.status = "failed";
        a.finishedAt = e.at;
      } else {
        a.status = "paused";
        blocked = a;
      }
    }
    if (e.kind === "deploymentUnknown") {
      a.status = "paused";
      blocked = a;
      a.output = e.reason ?? null;
      a.deployment = { status: "unknown", operation: e.operation };
    } else if (
      [
        "deploymentRequested",
        "deploymentChecking",
        "deploymentVerified",
        "deploymentFailed",
        "deploymentAbsent",
      ].includes(e.kind)
    ) {
      if (a.status === "paused") {
        a.status = "running";
        a.output = null;
        a.recovery = undefined;
        blocked = undefined;
        run.status = "running";
      }
      a.deployment = {
        status:
          e.kind === "deploymentVerified"
            ? "succeeded"
            : e.kind === "deploymentFailed"
              ? "failed"
              : e.kind === "deploymentAbsent"
                ? "absent"
                : "pending",
        operation: e.operation,
      };
    }
    if (e.branchId) {
      const batch = (current.parallel ??= {
        concurrency: recorded?.parallel?.concurrency ?? 0,
        branches: [],
      });
      let branch = batch.branches.find((b) => b.id === e.branchId);
      if (!branch) {
        branch = {
          id: e.branchId,
          steps: [],
          current: 0,
          status: "running",
          milestones: [],
          waitingFor: [],
        };
        batch.branches.push(branch);
      }
      if (
        e.kind === "branchWorkspace" &&
        e.workspace &&
        !restricted(e.workspace)
      )
        branch.workspace = e.workspace;
      if (e.milestone) branch.milestones.push(e.milestone);
      if (e.kind === "branchSucceeded") branch.status = "succeeded";
      if (e.kind === "branchCancelled") branch.status = "cancelled";
      if (e.kind === "branchFailed") branch.status = "failed";
      if (e.kind === "branchStepStarted") branch.status = "running";
      if (e.branchStepId && e.branchAttempt) {
        const inner = findStep(branch.steps, e.branchStepId, coordinator);
        branch.current = branch.steps.indexOf(inner);
        const task = attempt(inner, e.branchAttempt, e.at);
        if (e.kind === "agentResult") task.outputs = e.result;
        if (
          e.kind === "branchStepSucceeded" ||
          e.kind === "branchFailed" ||
          e.kind === "branchCancelled"
        ) {
          task.status =
            e.kind === "branchStepSucceeded"
              ? "succeeded"
              : e.kind === "branchFailed"
                ? "failed"
                : "cancelled";
          task.finishedAt = e.at;
          task.error = e.error;
        }
      }
      continue;
    }
    if (e.kind === "workspaceChanges") {
      a.diff = e.diff;
      a.artifacts = e.artifacts;
    }
    const phase = integrationPhase.get(e.kind);
    if (phase) {
      const batch = (current.parallel ??= {
        concurrency: recorded?.parallel?.concurrency ?? 0,
        branches: [],
      });
      batch.integration = {
        ...batch.integration,
        status: phase,
        error: e.reason,
      };
      if (e.workspace && !restricted(e.workspace))
        batch.integration.workspace = e.workspace;
      if (e.resolutionAttempt) batch.integration.attempts = e.resolutionAttempt;
      if (e.head) batch.integration.head = e.head;
      if (e.kind === "validationStarted")
        batch.integration.validation = undefined;
      if (e.kind === "validationFinished")
        batch.integration.validation = e.result;
      continue;
    }
    if (e.kind === "routed") {
      a.routing = e.reason ?? "→ " + (e.to ?? "End");
      continue;
    }
    if (
      e.kind === "retryScheduled" ||
      e.kind === "stepFailed" ||
      e.kind === "stepSucceeded" ||
      e.kind === "succeeded" ||
      e.kind === "failed" ||
      e.kind === "cancelled" ||
      e.timedOut ||
      e.exitCode != null
    ) {
      if (a.finishedAt === null) {
        a.status =
          e.kind === "cancelled"
            ? "cancelled"
            : e.kind === "failed" ||
                e.kind === "retryScheduled" ||
                e.kind === "stepFailed" ||
                e.timedOut ||
                e.exitCode
              ? "failed"
              : "succeeded";
        a.finishedAt = e.at;
      }
    }
    // Completed results in the service are immutable within an Attempt.
    // Do not use even these until its own completion is in the prefix.
    if (
      e.kind === "stepFailed" ||
      e.kind === "stepSucceeded" ||
      (e.kind === "succeeded" && seconds)
    ) {
      const result = recorded?.attempts.find(
        (item) =>
          item.number === a.number &&
          (item.iteration ?? 1) === (a.iteration ?? 1),
      );
      if (
        result &&
        !restricted(result) &&
        result.status === a.status &&
        result.finishedAt === e.at
      ) {
        a.outputs = result.outputs;
        a.output = result.output;
      }
    }
    if (e.error) a.error = e.error;
    if (e.message) a.reason = e.message;
    if (e.outputs !== undefined) a.outputs = e.outputs;
  }
  return run;
}

function findStep(steps: Step[], id: string, host: string): Step {
  let step = steps.find((s) => s.id === id);
  if (!step) {
    step = { id, host, attempts: [] };
    steps.push(step);
  }
  return step;
}

function attempt(
  step: Step,
  number: number,
  at: number,
  iteration?: number,
): Attempt {
  let a = step.attempts.find(
    (a) => a.number === number && (a.iteration ?? 1) === (iteration ?? 1),
  );
  if (!a) {
    a = {
      number,
      iteration,
      startedAt: at,
      finishedAt: null,
      status: "running",
      output: null,
    };
    step.attempts.push(a);
  }
  return a;
}

export function Modes({
  edit,
  replaying,
  available,
  seek,
}: {
  edit?: () => void;
  replaying: boolean;
  available: number;
  seek: (index?: number) => void;
}) {
  return (
    <div className="modes">
      {edit && (
        <button
          aria-label="Edit"
          title="Edit the latest Workflow file"
          onClick={edit}
        >
          Edit
        </button>
      )}
      <button aria-pressed={!replaying} onClick={() => seek()}>
        <i />
        Live
      </button>
      <button
        aria-label="Replay"
        aria-pressed={replaying}
        disabled={!available}
        onClick={() => {
          if (!replaying) seek(available - 1);
        }}
      >
        <History />
        Replay
      </button>
    </div>
  );
}

export function Scrubber({
  event,
  index,
  count,
  seek,
}: {
  event: Activity;
  index: number;
  count: number;
  seek: (index: number) => void;
}) {
  return (
    <div className="scrubber">
      <Time at={event.at} />
      <button
        aria-label="Previous event"
        disabled={!index}
        onClick={() => seek(index - 1)}
      >
        ◀
      </button>
      <input
        type="range"
        aria-label="Replay to event"
        min={0}
        max={count - 1}
        value={index}
        onChange={(e) => seek(e.currentTarget.valueAsNumber)}
      />
      <button
        aria-label="Next event"
        disabled={index === count - 1}
        onClick={() => seek(index + 1)}
      >
        ▶
      </button>
      {index + 1} / {count}
    </div>
  );
}
