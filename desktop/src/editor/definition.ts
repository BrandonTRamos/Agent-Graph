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
  to: string;
  when?: {
    ref: string;
    exists?: boolean;
    equals?: unknown;
    fallback?: unknown;
  };
}
export interface Step {
  parallel?: unknown;
  subworkflow?: {
    file: string;
    scope: string;
    inputs: Record<string, unknown>;
  };
  loop?: {
    until: NonNullable<Route["when"]>;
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
  outputs: Schema;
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

type Vertex = Pick<Step, "id" | "next" | "loop">;
export function routes(step: Vertex): Route[] {
  return [
    ...(step.next ?? []),
    ...(step.loop?.fallback ? [{ to: step.loop.fallback }] : []),
  ];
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
