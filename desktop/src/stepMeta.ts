import { evidence, redact, restricted, type Visibility } from "./evidence";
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

export function stepKind(def?: RichDefinition, step?: Step): StepKind {
  const d = def ?? (step as RichDefinition | undefined);
  if (d?.loop || step?.limit || (step?.iterations?.length ?? 0) > 1)
    return "loop";
  if (d?.subworkflow || step?.iterations?.length) return "subworkflow";
  if (d?.parallel || step?.parallel) return "parallel";
  if (d?.review) return "review";
  if (d?.github) return "github";
  if (d?.agent) return "agent";
  if (d?.command) return "command";
  if (d?.typescript || d?.scriptFile)
    return d.profile === "deployment" || d.typescript?.target
      ? "deployment"
      : "typescript";
  if (d?.waitSeconds != null || ((!def || def === step) && step?.id === "wait"))
    return "wait";
  const attempt = step && latest(step);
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

export function isInternalStep(def?: RichDefinition, step?: Step) {
  if (!hidden(def?.metadata) && typeof def?.metadata?.internal === "boolean")
    return def.metadata.internal;
  return stepKind(def, step) === "data";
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
  return step?.limit ?? def?.loop?.maxIterations ?? 5;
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
    if (!step) break;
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

// Each call names the *inner* step, but its iteration belongs to its caller.
export function eventStack(e: Activity): Drill[] {
  const calls = e.callPath ?? [];
  return calls.map((call, i) => ({
    stepId: i ? calls[i - 1].stepId : e.stepId,
    iteration: call.iteration,
  }));
}

export function scopeEvents(events: Activity[], levels: Drill[], run: Run) {
  const ids = new Set(run.steps.map((s) => s.id));
  return events.flatMap((e) => {
    const calls = e.callPath ?? [];
    if (calls.some(hidden)) return [];
    if (calls.length !== levels.length) return [];
    if (
      !levels.every(
        ({ stepId, iteration }, i) =>
          (i ? calls[i - 1].stepId : e.stepId) === stepId &&
          calls[i].iteration === iteration,
      )
    )
      return [];
    const leaf = calls.at(-1);
    if (!ids.has(leaf?.stepId ?? e.stepId)) return [];
    return leaf ? [{ ...e, stepId: leaf.stepId, attempt: leaf.attempt }] : [e];
  });
}
