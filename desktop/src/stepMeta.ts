import { evidence, redact, restricted, type Visibility } from "./evidence";
import type { Step as EditorStep } from "./editor/definition";
import type { Activity, Definition, Run, Step } from "./service";
import { latest, stateOf } from "./presentation";

export type RichDefinition = Omit<Definition, "next" | "position"> & {
  metadata?: { internal?: boolean; summary?: string };
  description?: string;
  agent?: { provider?: string; model?: string };
  github?: { action?: string };
  review?: { strategy?: string };
  approval?: unknown;
  profile?: unknown;
  waitSeconds?: number;
  parallel?: unknown;
  result?: unknown;
  position?: { x?: number; y?: number; editorGroup?: string };
  next?: { to: string; when?: unknown; metadata?: { label?: string } }[];
};

export type StepKind =
  | "agent"
  | "review"
  | "command"
  | "github"
  | "typescript"
  | "deployment"
  | "subworkflow"
  | "loop"
  | "parallel"
  | "wait"
  | "data";

export function humanize(value: string) {
  const words = redact(value)
    .trim()
    .replace(/([a-z0-9])([A-Z])/g, "$1 $2")
    .replace(/[_-]+/g, " ")
    .toLowerCase();
  return words.charAt(0).toUpperCase() + words.slice(1);
}

export function hidden(value: unknown) {
  return (
    !!value && typeof value === "object" && !!restricted(value as Visibility)
  );
}

export function definition(run: Run, step: Step): RichDefinition | undefined {
  const def = run.snapshot?.definition.steps?.find((s) => s.id === step.id);
  return hidden(def) ? undefined : ((def ?? step) as RichDefinition);
}

export function classifyStepKind(def?: RichDefinition | EditorStep): StepKind {
  if (def?.loop) return "loop";
  if (def?.subworkflow) return "subworkflow";
  if (def?.review) return "review";
  if (def?.agent) return "agent";
  if (def?.github) return "github";
  if (def?.typescript || def?.scriptFile)
    return def.profile === "deployment" || def.typescript?.target
      ? "deployment"
      : "typescript";
  if (def?.command) return "command";
  if (def?.parallel) return "parallel";
  if (def?.waitSeconds != null) return "wait";
  return "data";
}

// Legacy watch streams may only have runtime evidence for a step's kind.
export function stepKind(def?: RichDefinition, step?: Step): StepKind {
  const kind = classifyStepKind(def ?? step);
  if (kind !== "data" || !step || (def && def !== step)) return kind;
  if (step.limit || (step.iterations?.length ?? 0) > 1) return "loop";
  if (step.iterations?.length) return "subworkflow";
  if (step.id === "wait") return "wait";
  const attempt = latest(step);
  if (attempt?.session) return "agent";
  if (attempt?.deployment) return "deployment";
  return "data";
}

export function stepTitle(def?: RichDefinition, step?: Step) {
  return redact(
    def?.name?.trim() ||
      step?.name?.trim() ||
      (step?.id.includes(" ")
        ? step.id
        : humanize(step?.id ?? def?.id ?? "Step")),
  );
}

export function isInternalStepDef(
  def: RichDefinition | EditorStep,
  kind = classifyStepKind(def),
) {
  if (!hidden(def?.metadata) && typeof def?.metadata?.internal === "boolean")
    return def.metadata.internal;
  return kind === "data";
}

const actions = new Map(
  Object.entries({
    readiness: "Check access",
    readIssue: "Read issue",
    publish: "Open/update PR",
    requestReviews: "Request reviews",
    inspectPull: "Wait for CI & reviews",
    merge: "Merge PR",
    verifyDeployment: "Verify deployment",
    updatePull: "Update PR",
  }),
);

export function providerName(provider?: string) {
  return provider === "agy"
    ? "Antigravity"
    : provider
      ? humanize(provider)
      : "Agent";
}

export function loopLimit(def?: RichDefinition, step?: Step) {
  return (
    step?.limit ??
    (!hidden(def?.loop) ? def?.loop?.maxIterations : undefined) ??
    5
  );
}

export function metadataSummary(def?: RichDefinition) {
  const summary = def?.metadata?.summary;
  return !hidden(def?.metadata) && typeof summary === "string"
    ? redact(summary.trim())
    : undefined;
}

export function stepSummary(
  def?: RichDefinition,
  step?: Step,
  snapshot?: Run["snapshot"],
): string {
  const summary = metadataSummary(def);
  if (summary) return summary;
  const kind = stepKind(def, step);
  switch (kind) {
    case "agent": {
      const agent = def?.agent ?? (step && latest(step)?.session);
      if (hidden(agent)) return "Agent";
      return [
        providerName(agent?.provider),
        agent?.model && redact(agent.model),
      ]
        .filter(Boolean)
        .join(" · ");
    }
    case "review": {
      const strategy = !hidden(def?.review) && def?.review?.strategy;
      return (
        "Multi-agent review" +
        (strategy && !strategy.includes("{{") ? " · " + redact(strategy) : "")
      );
    }
    case "github": {
      const action = !hidden(def?.github) && def?.github?.action;
      return action
        ? "GitHub · " + (actions.get(action) ?? humanize(action))
        : "GitHub";
    }
    case "command": {
      if (hidden(def?.command)) return "Run command";
      const argv = def?.command?.argv ?? [];
      const command = /^(.*\/)?(ba|da|z)?sh$/.test(argv[0])
        ? argv.slice(2).join(" ")
        : argv.join(" ");
      const line = redact(command)
        .split("\n")
        .map((s) => s.trim())
        .find((s) => s && !s.startsWith("#"));
      return !line
        ? "Run command"
        : line.length > 36
          ? line.slice(0, 35) + "…"
          : line;
    }
    case "typescript":
    case "deployment":
      return def?.scriptFile
        ? "Script · " + redact(def.scriptFile)
        : humanize(kind);
    case "loop":
    case "subworkflow": {
      const child = step?.iterations?.at(-1);
      const loop = kind === "loop";
      if (child && !restricted(child)) {
        const active = child.steps.find(
          (s) => !restricted(s) && stateOf(child, s) === "running",
        );
        const inner = child.snapshot ?? snapshot;
        const title =
          active &&
          !hidden(inner) &&
          stepTitle(definition({ ...child, snapshot: inner }, active), active);
        const progress = loop
          ? `Pass ${step!.iterations!.length} of ${loopLimit(def, step)}`
          : "Subworkflow";
        return (
          progress +
          " · " +
          humanize(child.status) +
          (title ? ": " + title : "")
        );
      }
      if (loop) return `Loop · up to ${loopLimit(def, step)} passes`;
      const file =
        !hidden(def?.subworkflow) &&
        def?.subworkflow?.file?.replace(/\.workflow\.json$/, "");
      return file ? "Subworkflow · " + redact(file) : "Subworkflow";
    }
    case "wait":
      return def?.waitSeconds != null ? `Wait ${def.waitSeconds} s` : "Wait";
    case "parallel":
      return "Parallel branches";
    case "data":
      return "Internal routing";
  }
}

export function formatCondition(when: unknown) {
  if (
    !when ||
    typeof when !== "object" ||
    hidden(when) ||
    !("ref" in when) ||
    typeof when.ref !== "string"
  )
    return "Condition unavailable";
  const key = when.ref.split(".").at(-1) ?? "";
  const ref = redact(key)
    .replace(/([a-z])([A-Z])/g, "$1 $2")
    .toLowerCase();
  if ("equals" in when) {
    const value = JSON.parse(evidence({ condition: { [key]: when.equals } }))
      .condition?.[key];
    return ref + " = " + evidence(value);
  }
  return (
    ref +
    ("exists" in when && when.exists === false ? " is missing" : " exists")
  );
}

export function edgeLabel(
  sourceDef: RichDefinition,
  targetId: string,
  recoveryCategory?: string,
) {
  const edge = sourceDef.next?.find((e) => e.to === targetId);
  if (hidden(edge)) return;
  if (
    !hidden(edge?.metadata) &&
    typeof edge?.metadata?.label === "string" &&
    edge.metadata.label.trim()
  )
    return redact(edge.metadata.label.trim());
  if (recoveryCategory) return "On " + humanize(recoveryCategory).toLowerCase();
  if (sourceDef.loop?.fallback === targetId) return "At loop limit";
  if (edge?.when) return formatCondition(edge.when);
}

export type Drill = { stepId: string; iteration: number };
export type DrillLevel = Drill & { step: Step; def?: RichDefinition };

export function canInspect(child: Run | undefined, snapshot?: Run["snapshot"]) {
  return (
    !!child &&
    !restricted(child) &&
    !hidden(child.snapshot ?? snapshot) &&
    child.steps.some((s) => !restricted(s))
  );
}

export function latestPass(step: Step, snapshot?: Run["snapshot"]) {
  const calls = step.iterations ?? [];
  for (let i = calls.length - 1; i >= 0; i--) {
    if (canInspect(calls[i], snapshot)) return i + 1;
  }
  return !calls.length &&
    snapshot &&
    !hidden(snapshot) &&
    snapshot.definition.steps?.some((d) => !hidden(d))
    ? 1
    : undefined;
}

// The service stores a single frozen child definition per call site. Each
// invocation supplies its own runtime state and resolved inputs.
export function resolveScope(root: Run, stack: Drill[]) {
  let run = root;
  const levels: DrillLevel[] = [];
  for (const frame of stack) {
    const step = run.steps.find((s) => s.id === frame.stepId && !restricted(s));
    // A branch call belongs to its branch step, even if Replay assembled
    // iterations on the parallel container from the event path.
    if (!step || definition(run, step)?.parallel || step.parallel) break;
    const child = step.iterations?.[frame.iteration - 1];
    const snapshot = child?.snapshot ?? run.snapshot?.children?.[step.id];
    if (hidden(child) || hidden(snapshot)) break;
    if (
      !child &&
      (step.iterations?.length ||
        frame.iteration !== 1 ||
        !snapshot?.definition.steps?.length)
    )
      break;
    const steps = child
      ? child.steps.filter((s) => !restricted(s))
      : snapshot!.definition
          .steps!.filter((d) => !hidden(d))
          .map(({ id }) => ({ id, host: step.host, attempts: [] }));
    if (!steps.length) break;
    levels.push({ ...frame, step, def: definition(run, step) });
    run = {
      ...(child ?? {
        id: root.id,
        coordinator: root.coordinator,
        startedAt: root.startedAt,
        finishedAt: null,
        remainingEffects: null,
        status: "waiting",
      }),
      steps,
      snapshot: snapshot && {
        ...snapshot,
        inputs: child?.inputs ?? snapshot.inputs,
      },
    };
  }
  return { run, levels };
}

// ReviewRound matches by step, attempt and call path. Parallel branches can
// share all three, so keep their streams separate before reconstructing rounds.
export function reviewBranch(event: Activity) {
  return event.branchId
    ? JSON.stringify([event.branchId, event.branchStepId])
    : "";
}

// Each call names the *inner* step, but its iteration belongs to its caller.
export function eventStack(e: Activity): Drill[] {
  const calls = e.callPath ?? [];
  return calls.map((call, i) => ({
    stepId: i ? calls[i - 1].stepId : e.stepId,
    iteration: call.iteration,
  }));
}

// A branch is not a callPath frame. Its parked iterations are stored on
// the branch step, so a path through the caller's iterations can miss them.
function hiddenBranchCall(step: Step, event: Activity, depth: number) {
  let current: Step | undefined = step;
  const calls = event.callPath ?? [];
  for (let i = depth; i < calls.length; i++) {
    const call = calls[i];
    const batch: Step["parallel"] = current?.parallel;
    if (batch) {
      if (restricted(batch)) return true;
      const branch: (typeof batch.branches)[number] | undefined =
        batch.branches.find((b) => b.id === event.branchId);
      if (branch && restricted(branch)) return true;
      const inner: Step | undefined = branch?.steps.find(
        (s) => s.id === event.branchStepId,
      );
      if (
        inner &&
        (restricted(inner) ||
          hidden(
            inner.attempts.find((a) => a.number === (event.branchAttempt ?? 1)),
          ))
      )
        return true;
      if (inner?.iterations?.length) current = inner;
    }
    const child: Run | undefined = current?.iterations?.[call.iteration - 1];
    if (hidden(child)) return true;
    current = child?.steps.find((s) => s.id === call.stepId);
    if (!current) break;
    if (
      restricted(current) ||
      hidden(current.attempts.find((a) => a.number === call.attempt))
    )
      return true;
  }
  return false;
}

export function scopeEvents(events: Activity[], levels: Drill[], run: Run) {
  const steps = new Map(run.steps.map((s) => [s.id, s]));
  return events.flatMap((e) => {
    const calls = e.callPath ?? [];
    if (calls.some(hidden)) return [];
    if (calls.length < levels.length) return [];
    if (
      !levels.every(
        ({ stepId, iteration }, i) =>
          (i ? calls[i - 1].stepId : e.stepId) === stepId &&
          calls[i].iteration === iteration,
      )
    )
      return [];
    const current = levels.length ? calls[levels.length - 1] : e;
    const step = steps.get(current.stepId);
    if (!step || restricted(step)) return [];
    if (e.branchId && calls.length && hiddenBranchCall(step, e, levels.length))
      return [];
    if (!levels.length && (!e.callPath || calls.length)) return [e];
    return [
      {
        ...e,
        stepId: current.stepId,
        attempt: current.attempt,
        callPath:
          calls.length > levels.length ? calls.slice(levels.length) : undefined,
      },
    ];
  });
}
