import { classifyStepKind, isInternalStepDef } from "../stepMeta";
import type { GitHub } from "./GitHub";
import type { Command, Profile } from "./Command";
import type { XYPosition } from "@xyflow/react";

export interface Source {
  file: string;
  project?: string;
}

export interface Field {
  type: "string" | "integer" | "number" | "boolean" | "object" | "array";
  title?: string;
  description?: string;
  minimum?: number;
  maximum?: number;
  enum?: unknown[];
  default?: unknown;
}

export interface Schema {
  type: "object";
  properties: Record<string, Field>;
  required?: string[];
}

export interface Route {
  metadata?: Record<string, unknown>;
  to: string;
  when?: {
    ref: string;
    exists?: boolean;
    equals?: unknown;
    fallback?: unknown;
  };
}
export interface Step {
  metadata?: Record<string, unknown>;
  review?: {
    repository: string;
    base: string;
    head: string;
    reviewers: unknown;
    strategy: string;
  };
  recovery?: Record<
    string,
    { maxRetries?: number; delaySeconds?: number; fallback?: string }
  >;
  parallel?: unknown;
  subworkflow?: {
    file: string;
    scope: string;
    inputs: Record<string, unknown>;
  };
  // A Subworkflow Loop stops on until. An inline Loop holds its body in steps.
  loop?: {
    until?: NonNullable<Route["when"]>;
    steps?: Step[];
    maxIterations?: number;
    onLimit?: string;
    fallback?: string;
  };
  agent?: {
    provider: string;
    model: string;
    effort: string;
    resume?: string;
    confirmTools?: boolean;
  };
  command?: Command;
  github?: GitHub;
  approval?: string;
  profile?: Profile;
  id: string;
  name?: string;
  position?: Partial<XYPosition> & { editorGroup?: string };
  waitSeconds?: number;
  prompt?: string;
  promptFile?: string;
  scriptFile?: string;
  typescript?: {
    inputSchema: Schema;
    inputs: Record<string, unknown>;
    target?: string;
    timeoutSeconds?: number;
  };
  result?: Record<string, unknown>;
  // Absent only on an inline Loop, whose body Steps carry the outputs.
  outputs?: Schema;
  next?: Route[];
}

export interface Trigger {
  id: string;
  kind: "schedule" | "github" | "workflow" | "webhook" | "manual" | "agent";
  filter?: unknown;
  inputs: unknown;
  file?: string;
  repository?: string;
  everySeconds?: number;
}

export interface Definition {
  description?: string;
  metadata?: Record<string, unknown>;
  triggers?: Trigger[];
  overlap?: { policy: string; groupBy?: string[] };
  outputs?: Schema;
  result?: Record<string, unknown>;
  layout?: { collapsedGroups?: string[] };
  version: number;
  name: string;
  inputs: Schema;
  steps: Step[];
}

export interface Workflow {
  revision: string;
  definition: Definition;
  files: Record<string, string>;
}

const kindLabels = {
  loop: "Loop",
  subworkflow: "Subworkflow",
  review: "Review",
  agent: "Agent",
  github: "GitHub",
  deployment: "Deployment",
  typescript: "TypeScript",
  command: "Command",
  parallel: "Parallel",
  wait: "Wait",
  data: "Data",
} as const;

// Every Step, followed by the Steps of its inline Loop body.
export function allSteps(steps: Step[]): Step[] {
  return steps.flatMap((s) => [s, ...allSteps(s.loop?.steps ?? [])]);
}

export function stepKindLabel(step: Step) {
  return kindLabels[classifyStepKind(step)];
}

export function isInternalStep(step: Step) {
  return isInternalStepDef(step);
}

export function editMetadata(
  original: Step["metadata"],
  key: string,
  value?: string | boolean,
) {
  const metadata = { ...original };
  if (value === undefined || value === "") delete metadata[key];
  else metadata[key] = value;
  return Object.keys(metadata).length ? metadata : undefined;
}

function words(text: string) {
  return text
    .replace(/([a-z])([A-Z])/g, "$1 $2")
    .replace(/[_-]+/g, " ")
    .toLowerCase();
}

export function stepSubtitle(step: Step) {
  const summary = step.metadata?.summary;
  if (typeof summary === "string" && summary.trim()) return summary;
  const kind = stepKindLabel(step);
  if (step.subworkflow) {
    const child =
      step.subworkflow.file?.replace(/\.workflow\.json$/, "") ||
      "Choose a workflow";
    return (
      kind +
      " · " +
      child +
      (step.loop ? " (×" + (step.loop.maxIterations ?? 5) + ")" : "")
    );
  }
  if (step.review)
    return step.review.strategy ? "Review · " + step.review.strategy : kind;
  if (step.agent) {
    const { provider, model } = step.agent;
    if (!provider) return kind;
    const name =
      provider === "agy"
        ? "Antigravity"
        : provider.charAt(0).toUpperCase() + provider.slice(1);
    return [name, model].filter(Boolean).join(" · ");
  }
  if (step.github) {
    if (!step.github.action) return kind;
    const action = words(step.github.action)
      .replace("pull", "PR")
      .replace(/^merge$/, "merge PR");
    return "GitHub · " + action.charAt(0).toUpperCase() + action.slice(1);
  }
  if (step.command?.argv?.[0]) return "Command · " + step.command.argv[0];
  if (step.scriptFile) return kind + " · " + step.scriptFile;
  if (step.waitSeconds !== undefined)
    return "Wait · " + step.waitSeconds + " s";
  if (step.result)
    return [kind, Object.keys(step.result).join(", ")]
      .filter(Boolean)
      .join(" · ");
  return kind;
}

export function changeCondition(
  when: Route["when"],
  ref: string,
  exists: boolean,
) {
  const next = { ...when, ref };
  delete next.fallback;
  if (exists) {
    delete next.equals;
    next.exists = true;
  } else {
    delete next.exists;
    next.equals = "";
  }
  return next;
}

export function conditionLabel(when: NonNullable<Route["when"]>) {
  const ref = when.ref
    .replace(/^steps\.([^.]+)\.outputs\./, "$1.")
    .replace(/^loop\.previous\.([^.]+)\.outputs\./, "previous $1.")
    .replace(/^inputs\./, "");
  const value =
    typeof when.equals === "string" ? when.equals : JSON.stringify(when.equals);
  return when.exists ? ref + " exists" : ref + " = " + (value || '""');
}

export function humanRouteLabel(route: Route, fallbackKind?: string) {
  const label = route.metadata?.label;
  if (typeof label === "string" && label.trim()) return label;
  if (fallbackKind === "loop") return "At loop limit";
  if (fallbackKind) return "On " + words(fallbackKind);
  if (!route.when) return "Otherwise";
  return (route.when.exists ? "When " : "") + conditionLabel(route.when);
}

type Vertex = Pick<Step, "id" | "next" | "loop" | "recovery">;
export function routes(step: Vertex): (Route & { fallbackKind?: string })[] {
  const edges: (Route & { fallbackKind?: string })[] = [...(step.next ?? [])];
  if (step.loop?.fallback)
    edges.push({ to: step.loop.fallback, fallbackKind: "loop" });
  for (const [category, policy] of Object.entries(step.recovery ?? {})) {
    if (policy.fallback)
      edges.push({ to: policy.fallback, fallbackKind: category });
  }
  return edges;
}
// Assign ranks only after all incoming paths are accounted for. Unconnected
// or cyclic drafts still need selectable cards while they are being repaired.
export function arrange(steps: Vertex[]) {
  const incoming = new Map(steps.map((s) => [s.id, 0]));
  const lookup = new Map(steps.map((s) => [s.id, s]));
  for (const step of steps)
    for (const { to } of routes(step))
      incoming.set(to, (incoming.get(to) ?? 0) + 1);
  const rows: Vertex[][] = [];
  let ready = steps.filter((s) => !incoming.get(s.id));
  while (ready.length) {
    rows.push(ready);
    const next: Vertex[] = [];
    for (const s of ready)
      for (const { to } of routes(s)) {
        const count = incoming.get(to)! - 1;
        incoming.set(to, count);
        if (!count && lookup.has(to)) next.push(lookup.get(to)!);
      }
    ready = next;
  }
  for (const s of steps) if (incoming.get(s.id)) rows.push([s]);
  const positions = new Map<string, XYPosition>();
  rows.forEach((row, r) =>
    row.forEach((s, i) =>
      positions.set(s.id, { x: (i - (row.length - 1) / 2) * 252, y: r * 120 }),
    ),
  );
  return positions;
}
