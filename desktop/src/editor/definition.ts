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

// Every Step, followed by the Steps of its inline Loop body.
export function allSteps(steps: Step[]): Step[] {
  return steps.flatMap((s) => [s, ...allSteps(s.loop?.steps ?? [])]);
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

// Every place a Step can go: its routes, a Loop's limit fallback and its
// recovery fallbacks.
function places(step: Step): string[] {
  return [
    ...(step.next ?? []).map((r) => r.to),
    ...(step.loop?.fallback ? [step.loop.fallback] : []),
    ...Object.values(step.recovery ?? {}).flatMap((r) =>
      r.fallback ? [r.fallback] : [],
    ),
  ];
}

// Steps of a list reachable from its first Step.
function reachable(list: Step[]): Set<string> {
  const byId = new Map(list.map((s) => [s.id, s]));
  const seen = new Set<string>();
  const visit = (id: string) => {
    const step = byId.get(id);
    if (!step || seen.has(id)) return;
    seen.add(id);
    places(step).forEach(visit);
  };
  if (list[0]) visit(list[0].id);
  return seen;
}

// Whether a Step of a list leads, by any route or fallback, to another.
export function leadsTo(list: Step[], from: string, to: string) {
  const first = list.find((s) => s.id === from);
  return !!first && reachable([first, ...list]).has(to);
}

// Remove a Step. Every route into it continues to where it went: its
// default route, or the one place all its routes go. Each route keeps its
// order, condition and label; none is merged with another to the same
// place. The removed Step's other routes and its fallbacks go with it.
// The Step stays, and the reason comes back as a string, when another
// Step or the Workflow result reads it or a Step reachable now would
// become unreachable. Removing the last Step of a Loop body removes the
// Loop.
export function removeStep(
  steps: Step[],
  id: string,
  context: { result?: unknown; files?: Record<string, string> } = {},
): Step[] | string {
  const place = placeOf(steps, id);
  if (!place) return steps;
  const loop = place.loops.at(-1);
  if (loop && place.siblings.length === 1)
    return removeStep(steps, loop.id, context);
  const list = place.siblings;
  const removed = list.find((s) => s.id === id)!;
  const routes = removed.next ?? [];
  const destinations = new Set(routes.map((r) => r.to));
  const onward =
    routes.find((r) => !r.when)?.to ??
    (destinations.size === 1 ? routes[0].to : undefined);
  const siblings = new Set(list.map((s) => s.id));
  const reconnect = (s: Step): Step => {
    const next = { ...s };
    const to = onward !== s.id ? onward : undefined;
    if (s.next)
      next.next = s.next.flatMap((route) =>
        route.to !== id ? [route] : to ? [{ ...route, to }] : [],
      );
    if (s.recovery) {
      next.recovery = {};
      for (const [category, rule] of Object.entries(s.recovery)) {
        if (rule.fallback !== id) next.recovery[category] = rule;
        else if (to) next.recovery[category] = { ...rule, fallback: to };
        else {
          const rest = { ...rule };
          delete rest.fallback;
          if (Object.keys(rest).length) next.recovery[category] = rest;
        }
      }
      if (!Object.keys(next.recovery).length) delete next.recovery;
    }
    if (s.loop?.fallback === id) {
      next.loop = { ...s.loop };
      // A limit fallback names a sibling, never the enclosing Loop.
      if (to && siblings.has(to)) next.loop.fallback = to;
      else {
        delete next.loop.fallback;
        if (next.loop.onLimit === "fallback") next.loop.onLimit = "pause";
      }
    }
    return next;
  };
  let rest = list.filter((s) => s !== removed).map(reconnect);
  // The first Step starts the list: the Step it led to takes its place.
  if (list[0] === removed && onward) {
    const first = rest.find((s) => s.id === onward);
    if (first) rest = [first, ...rest.filter((s) => s !== first)];
  }
  const before = reachable(list);
  const after = reachable(rest);
  // Nothing else may read the Step, or a Step in its Loop body.
  const gone = new Set(allSteps([removed]));
  const lost = [...gone].map((s) => s.id);
  const files = context.files ?? {};
  const reader = allSteps(steps).find(
    (s) =>
      !gone.has(s) && readsAny(textOf({ ...s, loop: undefined }, files), lost),
  );
  if (reader || readsAny(textOf(context.result ?? {}, files), lost))
    return (
      (reader ? reader.name || reader.id : "The Workflow result") +
      " reads " +
      (removed.name || removed.id) +
      ". Change that first."
    );
  const stranded = rest.find((s) => before.has(s.id) && !after.has(s.id));
  if (stranded)
    return (
      "Removing " +
      (removed.name || removed.id) +
      " would leave " +
      (stranded.name || stranded.id) +
      " unreachable. Remove or reconnect its route there first."
    );
  return mapLists(steps, (l) => (l === list ? rest : l));
}

// Dominators: for each Step of a list, the Steps every path from the first
// Step passes through to reach it, itself included. "" stands for the next
// pass of a Loop body, reached from every Step that routes back to the Loop.
// (The end of a list needs no entry: a connection starts from a Step that
// can already end the list, so every new path to the end passes it.)
function dominators(list: Step[]): Map<string, Set<string>> {
  const live = reachable(list);
  const byId = new Set(list.map((s) => s.id));
  const nodes = [...list.filter((s) => live.has(s.id)).map((s) => s.id), ""];
  const preds = new Map(nodes.map((id) => [id, [] as string[]]));
  for (const s of list)
    if (live.has(s.id)) {
      for (const to of places(s)) if (live.has(to)) preds.get(to)!.push(s.id);
      if (places(s).some((to) => !byId.has(to))) preds.get("")!.push(s.id);
    }
  const dom = new Map(
    nodes.map((id) => [id, new Set(id === nodes[0] ? [id] : nodes)]),
  );
  for (let changed = true; changed;) {
    changed = false;
    for (const id of nodes.slice(1)) {
      const [first, ...others] = preds.get(id)!.map((p) => dom.get(p)!);
      const next = new Set(id ? [id] : []);
      for (const x of first ?? [])
        if (others.every((d) => d.has(x))) next.add(x);
      if (next.size !== dom.get(id)!.size) {
        dom.set(id, next);
        changed = true;
      }
    }
  }
  return dom;
}

// Everything a Step reads: its JSON, with nested Steps, and prompt files.
function textOf(step: unknown, files: Record<string, string>) {
  const json = JSON.stringify(step) ?? "";
  const prompts = [...json.matchAll(/"promptFile":"([^"]+)"/g)];
  return json + prompts.map((m) => files[m[1]] ?? "").join("\n");
}

// The first of `ids` a text reads, as a field reference under `scope` or
// a resumed session.
function readsAny(text: string, ids: string[], scope = "(steps|previous)") {
  return ids.find((id) => {
    const name = id.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    return new RegExp(`${scope}\\.${name}(?![\\w-])|"resume":"${name}"`).test(
      text,
    );
  });
}

// Connect draws a default route from one Step to another. It is allowed
// from a Step without a default route, to another Step of the same list or
// to the first Step of a Loop in that list (the route then enters the
// Loop), when the target does not already lead back to it, and when every
// Step still runs after each Step it reads from. Anything else returns the
// reason as a string.
export function connect(
  steps: Step[],
  fromId: string,
  toId: string,
  files: Record<string, string> = {},
): Step[] | string {
  const place = placeOf(steps, fromId);
  const from = findStep(steps, fromId);
  if (!place || !from) return "Pick a Step to connect from.";
  const list = place.siblings;
  const name = (s: Step) => s.name || s.id;
  if ((from.next ?? []).some((r) => !r.when))
    return name(from) + " already has a default route.";
  // A Loop is entered through its first body Step.
  const entries = (s: Step): string[] =>
    s.loop?.steps[0] ? [s.id, ...entries(s.loop.steps[0])] : [s.id];
  const target = list.find((s) => entries(s).includes(toId));
  if (!target || target === from)
    return "Connect to another Step at the same level.";
  if ((from.next ?? []).some((r) => r.to === target.id))
    return name(from) + " already goes to " + name(target) + ".";
  const ahead = reachable([target, ...list.filter((s) => s !== target)]);
  if (ahead.has(from.id))
    return name(target) + " already leads back to " + name(from) + ".";
  const linked = { ...from, next: [...(from.next ?? []), { to: target.id }] };
  const rest = list.map((s) => (s === from ? linked : s));
  // A new way in can skip a Step another Step reads from.
  const before = dominators(list);
  const after = dominators(rest);
  for (const [id, was] of before) {
    const lost = [...was]
      .filter((x) => !after.get(id)?.has(x))
      .flatMap((x) => allSteps([list.find((s) => s.id === x)!]))
      .map((s) => s.id);
    if (!lost.length) continue;
    const reader = list.find((s) => s.id === id);
    const missing = reader
      ? readsAny(textOf(reader, files), lost)
      : readsAny(textOf(list, files), lost, "previous");
    if (missing)
      return (
        "Connecting " +
        name(from) +
        " to " +
        name(target) +
        " would let " +
        (reader ? name(reader) : "the next pass") +
        " run without " +
        name(findStep(steps, missing)!) +
        ", which it reads."
      );
  }
  return mapLists(steps, (l) => (l === list ? rest : l));
}

// A Parallel Step runs each path's Steps in order: one path per branch,
// or one path, named "item", per collection item. A path Step is a Data,
// Wait or Agent Step without routes; the last one returns the path's result.
interface ParallelConfig {
  collection?: string;
  steps?: Step[];
  branches?: { id: string; steps?: Step[] }[];
}

export function laneOf(step: Step, branch: string): Step[] | undefined {
  const parallel = step.parallel as ParallelConfig | undefined;
  if (!parallel) return;
  return parallel.collection
    ? branch === "item"
      ? (parallel.steps ?? [])
      : undefined
    : parallel.branches?.find((b) => b.id === branch)?.steps;
}

export function changeLane(
  steps: Step[],
  parallelId: string,
  branch: string,
  change: (lane: Step[]) => Step[],
): Step[] {
  const step = findStep(steps, parallelId);
  const lane = step && laneOf(step, branch);
  if (!step || !lane) return steps;
  const parallel = step.parallel as ParallelConfig;
  return replaceStep(steps, parallelId, {
    ...step,
    parallel: parallel.collection
      ? { ...parallel, steps: change(lane) }
      : {
          ...parallel,
          branches: parallel.branches!.map((b) =>
            b.id === branch ? { ...b, steps: change(lane) } : b,
          ),
        },
  });
}

// Insert a Step after another in a path. A Step added last takes over the
// path's result: it declares the same outputs and, unless it is an Agent,
// passes on the values of the Step before it.
export function addToLane(lane: Step[], after: string, step: Step): Step[] {
  const index = lane.findIndex((s) => s.id === after);
  if (index < 0) return lane;
  const previous = lane[index];
  let added = step;
  if (index === lane.length - 1 && previous.outputs) {
    added = { ...step, outputs: structuredClone(previous.outputs) };
    if (!step.agent)
      added.result = Object.fromEntries(
        Object.keys(previous.outputs.properties).map((key) => [
          key,
          "{{ path." + previous.id + ".outputs." + key + " }}",
        ]),
      );
  }
  return [...lane.slice(0, index + 1), added, ...lane.slice(index + 1)];
}

// Remove a Step from a path, unless the path would be empty, a later Step
// reads it, or it is last and the Step before it returns something else.
export function removeFromLane(lane: Step[], id: string): Step[] | string {
  const index = lane.findIndex((s) => s.id === id);
  if (index < 0) return lane;
  const removed = lane[index];
  const name = (s: Step) => s.name || s.id;
  if (lane.length === 1) return "A path keeps at least one Step.";
  const reader = lane
    .slice(index + 1)
    .find((s) => readsAny(JSON.stringify(s), [id], "path"));
  if (reader) return name(reader) + " reads " + name(removed) + ".";
  const previous = lane[index - 1];
  if (
    index === lane.length - 1 &&
    JSON.stringify(previous.outputs) !== JSON.stringify(removed.outputs)
  )
    return (
      name(removed) +
      " returns the path's result. Give " +
      name(previous) +
      " the same outputs first."
    );
  return lane.filter((s) => s !== removed);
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
