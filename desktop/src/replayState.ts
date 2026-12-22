// Replay draws the Run as it stood at a chosen event. Pure, so the Run
// view's tests can rebuild the same state.
import { hidden, restricted } from "./evidence.ts";
import { allSteps, type Step as StepDef } from "./editor/definition.ts";
import type { Activity, Attempt, Run, Step } from "./service";

function pausesRun(e: Activity) {
  return (
    [
      "approvalRequested",
      "paused",
      "integrationPaused",
      "deploymentUnknown",
      "interventionRequired",
    ].includes(e.kind) || e.outcome === "pause"
  );
}

const integrationPhase = new Map([
  ["integrationStarted", "merging"],
  ["resolutionStarted", "resolving"],
  ["validationStarted", "validating"],
  ["validationFinished", "validating"],
  ["integrationPaused", "paused"],
  ["integrationPublishing", "publishing"],
  ["integrated", "integrated"],
]);

// What is withheld from the reader now stays withheld in Replay.
const withheld = (step: Step) =>
  restricted(step) ? { visibility: "restricted" as const } : {};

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
    steps: source.steps.map((step) => ({
      id: step.id,
      host: step.host,
      name: step.name,
      next: step.next,
      position: step.position,
      attempts: [],
      ...withheld(step),
    })),
  };
  const steps = new Map(run.steps.map((s) => [s.id, s]));
  const recordedSteps = new Map(source.steps.map((s) => [s.id, s]));
  const frozen = hidden(snapshot) ? undefined : snapshot;
  const definitions = new Map(
    allSteps((frozen?.definition.steps ?? []) as unknown as StepDef[]).map(
      (s) => [s.id, s],
    ),
  );
  // Resume is recorded on the Run even when a nested Attempt was blocked.
  let blocked: Attempt | undefined;
  // The pass waiting for approval, and the Loop paused at its limit.
  let gate: Run | undefined;
  let held: Step | undefined;
  for (const e of events) {
    if (restricted(e)) continue;
    const step = steps.get(e.stepId);
    if (!step) continue;
    if (pausesRun(e)) run.status = "paused";
    if (e.kind === "approved" && gate) {
      gate.status = "running";
      gate = undefined;
    }
    if (e.kind === "loopExtended") {
      // The event names the extended Loop, which may be inside a pass.
      if (held && (!e.loop || e.loop.stepId === held.id) && e.limit)
        held.limit = e.limit;
      held = undefined;
      run.loopPause = undefined;
    }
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
      run.loopPause = undefined;
      gate = undefined;
      // As the service does: what was still running stops with the Run.
      if (run.status !== "succeeded") stop(run, run.status, e.at);
    }
    // A request inside a pass starts that pass: the Step waits for the
    // decision before its first Attempt.
    if (e.kind === "approvalRequested" && e.callPath?.length) {
      let parent = run;
      let current = step;
      attempt(current, e.attempt, e.at);
      for (const [i, call] of e.callPath.entries()) {
        const child = pass(current, call.iteration, parent, e.at);
        parent = child;
        current = findStep(child.steps, call.stepId, coordinator);
        if (i < e.callPath.length - 1) attempt(current, call.attempt, e.at);
      }
      parent.status = "paused";
      gate = parent;
      continue;
    }
    if (e.kind === "loopExtended") continue;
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
      const known = recorded?.iterations?.[call.iteration - 1]?.steps ?? [];
      const child = pass(current, call.iteration, parent, e.at);
      for (const s of known)
        if (restricted(s))
          Object.assign(findStep(child.steps, s.id, s.host), withheld(s));
      // A retried pass runs again.
      if (e.kind === "stepStarted" && child.status !== "running") {
        child.status = "running";
        child.finishedAt = null;
      }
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
    if (e.kind === "loopEvaluated" && e.outcome === "pause") {
      held = current;
      run.loopPause = {
        id: e.decision ?? "",
        stepId: current.id,
        limit: e.limit ?? current.limit ?? 0,
      };
    }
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
      const batch = (current.parallel ??= paths(
        definitions.get(current.id),
        e.callPath?.length ? undefined : frozen?.inputs,
        recorded?.parallel?.concurrency,
        coordinator,
      ));
      let branch = batch.branches.find((b) => b.id === e.branchId);
      if (!branch) {
        // A path the definition did not let Replay foresee.
        batch.partial = true;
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
      if (e.kind === "milestoneReached")
        for (const other of batch.branches) {
          const before = other.waitingFor.length;
          other.waitingFor = other.waitingFor.filter(
            (d) => d.branchId !== e.branchId || d.milestone !== e.milestone,
          );
          if (other.status === "blocked" && before && !other.waitingFor.length)
            other.status = "ready";
        }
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
          // The path moves on to its next Step, which waits for a slot.
          if (
            e.kind === "branchStepSucceeded" &&
            branch.current + 1 < branch.steps.length &&
            branch.status === "running"
          ) {
            branch.status = "ready";
            branch.current += 1;
          }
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

// A pass of a Loop, made when an event first names it.
function pass(loop: Step, iteration: number, parent: Run, at: number): Run {
  const children = (loop.iterations ??= []);
  return (children[iteration - 1] ??= {
    id: parent.id,
    coordinator: parent.coordinator,
    startedAt: at,
    status: "running",
    finishedAt: null,
    remainingEffects: null,
    snapshot: parent.snapshot?.children?.[loop.id],
    steps: [],
  });
}

// Stop what is still running when the Run ends, as the service does: the
// running Attempt, its running paths and its unfinished passes.
function stop(run: Run, status: Run["status"], at: number) {
  for (const step of run.steps) {
    const last = step.attempts.at(-1);
    if (last && (last.status === "running" || last.status === "paused")) {
      last.status = status;
      last.finishedAt = at;
    }
    for (const branch of step.parallel?.branches ?? [])
      if (branch.status === "running") {
        branch.status = "cancelled";
        const inner = branch.steps[branch.current]?.attempts.at(-1);
        if (inner?.status === "running") {
          inner.status = "cancelled";
          inner.finishedAt = at;
        }
      }
    const child = step.iterations?.at(-1);
    if (child && child.status !== "succeeded") {
      if (child.status === "running" || child.status === "paused") {
        child.status = status;
        child.finishedAt = at;
      }
      stop(child, status, at);
    }
  }
}

// Every path of a Parallel Step as it stands before its first Step starts:
// from the definition, or for a collection from the Run's inputs. When the
// paths cannot be known, Replay adds each as its events name it and marks
// the batch partial.
function paths(
  def: StepDef | undefined,
  inputs: unknown,
  concurrency: number | undefined,
  host: string,
): NonNullable<Step["parallel"]> {
  const config = (def?.parallel ?? {}) as {
    concurrency?: number;
    collection?: unknown;
    steps?: StepDef[];
    branches?: { id?: unknown; dependsOn?: unknown; steps?: StepDef[] }[];
  };
  const batch: NonNullable<Step["parallel"]> = {
    concurrency: concurrency ?? config.concurrency ?? 0,
    branches: [],
  };
  let items: unknown = config.branches;
  if (config.collection !== undefined) {
    const match =
      typeof config.collection === "string" &&
      /^\s*\{\{\s*inputs\.([A-Za-z0-9_.]+)\s*\}\}\s*$/.exec(config.collection);
    items = undefined;
    if (match) {
      let at = inputs;
      for (const key of match[1].split("."))
        at =
          at && typeof at === "object" && !hidden(at)
            ? (at as Record<string, unknown>)[key]
            : undefined;
      items = at;
    }
  }
  const list = Array.isArray(items) ? items : [];
  const known =
    list.length > 0 &&
    list.every(
      (item) =>
        item &&
        typeof item === "object" &&
        !hidden(item) &&
        typeof (item as { id?: unknown }).id === "string",
    );
  if (!known) return { ...batch, partial: true };
  for (const item of list as {
    id: string;
    dependsOn?: unknown;
    steps?: StepDef[];
  }[]) {
    const waitingFor = (Array.isArray(item.dependsOn) ? item.dependsOn : [])
      .filter(
        (d): d is { branchId: string; milestone: string } =>
          !!d &&
          typeof d.branchId === "string" &&
          typeof d.milestone === "string",
      )
      .map(({ branchId, milestone }) => ({ branchId, milestone }));
    const inner = config.collection !== undefined ? config.steps : item.steps;
    batch.branches.push({
      id: item.id,
      status: waitingFor.length ? "blocked" : "ready",
      current: 0,
      milestones: [],
      waitingFor,
      steps: (inner ?? []).map((s) => ({ id: s.id, host, attempts: [] })),
    });
  }
  return batch;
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
