import { classifyStepKind } from "../stepMeta";
import type { GitHub } from "./GitHub";
import type { Command, Profile } from "./Command";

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
  // A Loop holds its body in steps. Routing back to the Loop asks for another pass.
  loop?: {
    steps: Step[];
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
  // Legacy canvas coordinates. The editor keeps but never reads them.
  position?: Record<string, unknown>;
  waitSeconds?: number;
  prompt?: string;
  promptFile?: string;
  script?: string;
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
  layout?: Record<string, unknown>;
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

export function findStep(steps: Step[], id: string): Step | undefined {
  return allSteps(steps).find((s) => s.id === id);
}

// The list that holds a Step and the Loops around it, innermost last.
export function placeOf(
  steps: Step[],
  id: string,
  loops: Step[] = [],
): { siblings: Step[]; loops: Step[] } | undefined {
  if (steps.some((s) => s.id === id)) return { siblings: steps, loops };
  for (const s of steps)
    if (s.loop) {
      const found = placeOf(s.loop.steps, id, [...loops, s]);
      if (found) return found;
    }
}

// Apply a change to every Step list in the file, Loop bodies included.
export function mapLists(
  steps: Step[],
  change: (list: Step[]) => Step[],
): Step[] {
  return change(steps).map((s) =>
    s.loop
      ? { ...s, loop: { ...s.loop, steps: mapLists(s.loop.steps, change) } }
      : s,
  );
}

export function replaceStep(steps: Step[], id: string, next: Step): Step[] {
  return mapLists(steps, (list) => list.map((s) => (s.id === id ? next : s)));
}

// Insert a Step after another in the same list. It takes over the earlier
// Step's default route, so the path runs through it.
export function insertAfter(steps: Step[], after: string, step: Step): Step[] {
  return mapLists(steps, (list) => {
    const index = list.findIndex((s) => s.id === after);
    if (index < 0) return list;
    const previous = list[index];
    const routes = previous.next ?? [];
    const defaults = routes.filter((r) => !r.when);
    const inserted = defaults.length ? { ...step, next: defaults } : step;
    const linked = {
      ...previous,
      next: [...routes.filter((r) => r.when), { to: step.id }],
    };
    return [
      ...list.slice(0, index),
      linked,
      inserted,
      ...list.slice(index + 1),
    ];
  });
}

// Remove a Step and every fallback and Loop fallback to it. Routes into it
// continue to its default route, so removing a Step keeps the path whole.
export function removeStep(steps: Step[], id: string): Step[] {
  const removed = findStep(steps, id);
  const onward = removed?.next?.find((r) => !r.when)?.to;
  return mapLists(steps, (list) =>
    list
      .filter((s) => s.id !== id)
      .map((s) => {
        const next = { ...s };
        if (s.next)
          next.next = s.next.flatMap((edge) =>
            edge.to !== id
              ? [edge]
              : onward &&
                  onward !== s.id &&
                  !s.next!.some((r) => r.to === onward)
                ? [{ ...edge, to: onward }]
                : [],
          );
        if (s.recovery) {
          next.recovery = { ...s.recovery };
          for (const [category, rule] of Object.entries(s.recovery)) {
            if (rule.fallback !== id) continue;
            const { fallback, ...rest } = rule;
            if (Object.keys(rest).length) next.recovery[category] = rest;
            else delete next.recovery[category];
          }
          if (!Object.keys(next.recovery).length) delete next.recovery;
        }
        if (s.loop?.fallback === id) {
          next.loop = { ...s.loop };
          delete next.loop.fallback;
          if (next.loop.onLimit === "fallback") next.loop.onLimit = "pause";
        }
        return next;
      }),
  );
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
