import { allSteps } from "./editor/definition.ts";
import type { Step as Defined } from "./editor/definition";
import type { Activity, Run } from "./service";

// The service must authorize and redact before sending. Also honor visibility
// markers on individual evidence values and mask common credential formats.
export interface Visibility {
  visibility?: "public" | "restricted";
  sensitive?: boolean;
}

export function restricted(value: Visibility) {
  return value.sensitive || value.visibility === "restricted";
}

// A value the service marked as restricted or sensitive.
export const hidden = (value: unknown) =>
  !!value && typeof value === "object" && !!restricted(value as Visibility);

export function redact(value: string) {
  return value
    .replace(
      /(?:gh[pousr]_|github_pat_|\bsk-|xox[baprs]-)[a-z0-9_-]{8,}|(?:AKIA|ASIA)[A-Z0-9]{16}/gi,
      "[Redacted]",
    )
    .replace(/\b(Bearer|Basic)\s+[^\s"',]+/gi, "$1 [Redacted]")
    .replace(
      /(?:\b|(?<=_))(token|password|secret|api[_-]?key|authorization|credential|private[_-]?key|access[_-]?key|cookie)(["']?\s*[:=]\s*["']?)[^\s"',]+/gi,
      "$1$2[Redacted]",
    );
}

export function evidence(data: unknown) {
  if (data === undefined) return "Unavailable";
  if (data === "") return "Empty string";
  if (typeof data === "string") return redact(data);
  if (data && typeof data === "object" && Object.keys(data).length === 0)
    return Array.isArray(data) ? "Empty list" : "Empty object";
  return JSON.stringify(
    data,
    (key, value) => {
      if (
        /password|secret|token|api[_-]?key|authorization|credential|private[_-]?key|access[_-]?key|cookie/i.test(
          key,
        )
      )
        return "[Redacted]";
      if (value && typeof value === "object" && restricted(value))
        return "[Redacted]";
      return typeof value === "string" ? redact(value) : value;
    },
    2,
  );
}

// A Step or a path of a Parallel Step, as defined or as recorded.
interface Node extends Visibility {
  id: string;
  // A path's own Steps.
  steps?: Node[];
  loop?: { steps?: Node[] };
  iterations?: { steps: Node[] }[];
  // A definition keeps its paths in branches, or one path for every item of
  // a collection in steps.
  parallel?: { steps?: Node[]; branches?: Node[] };
  // What a path waits for in another.
  dependsOn?: { branchId: string }[];
  waitingFor?: { branchId: string }[];
}

// Whether a Step or path is withheld at any depth.
export const withholds = (nodes: Node[]): boolean =>
  nodes.some(
    (n) =>
      restricted(n) ||
      withholds(n.steps ?? []) ||
      withholds(n.loop?.steps ?? []) ||
      (n.iterations ?? []).some((pass) => withholds(pass.steps)) ||
      withholds(n.parallel?.steps ?? []) ||
      withholds(n.parallel?.branches ?? []),
  );

// Apply a change to every Step and path under a key that a definition shares
// with its records. A Step's ID is unique in its Workflow, so it is the key.
// Paths and their Steps repeat IDs, so their key names where they are. The
// items of a collection share the Steps of one defined path, and its empty ID.
// The change also gets the start of the key, which the paths beside it share.
type Change = (node: Node, key: string, at: string) => Node;
const SEP = "\0";
function mapNodes(
  nodes: Node[],
  collections: Set<string>,
  change: Change,
  at = "",
  path?: string,
): Node[] {
  const map = (nodes: Node[], at?: string, path?: string) =>
    mapNodes(nodes, collections, change, at, path);
  return nodes.map((node) => {
    const key = at + node.id;
    const { steps, loop, iterations, parallel } = node;
    const next = { ...node };
    if (steps) next.steps = map(steps, path ?? key + SEP);
    if (Array.isArray(loop?.steps))
      next.loop = { ...loop, steps: map(loop.steps) };
    if (iterations)
      next.iterations = iterations.map((pass) => ({
        ...pass,
        steps: map(pass.steps),
      }));
    if (parallel) {
      const { steps, branches } = parallel;
      const item = key + SEP + SEP;
      next.parallel = {
        ...parallel,
        ...(steps && { steps: map(steps, item) }),
        ...(Array.isArray(branches) && {
          branches: map(
            branches,
            key + SEP,
            collections.has(node.id) ? item : undefined,
          ),
        }),
      };
    }
    return change(next, key, at);
  });
}

const stepsOf = (run: Run) =>
  hidden(run.snapshot) || hidden(run.snapshot?.definition)
    ? []
    : ((run.snapshot?.definition.steps ?? []) as unknown as Defined[]);

// The IDs of the Steps a snapshot withholds.
const withheldIn = (run: Run) =>
  new Set(
    allSteps(stepsOf(run))
      .filter(hidden)
      .map((s) => s.id),
  );

// The Run as its reader may see it, before any view reads it. A Step or path
// withheld anywhere, in the Run, one pass or the snapshot, is withheld
// everywhere, and so is a decision about it. The snapshot and the passes keep
// it, marked, so that totals and routes can tell that something is missing.
export function visibleRun(run: Run): Run {
  const defs = stepsOf(run) as unknown as Node[];
  const records = run.steps as unknown as Node[];
  const listed = new Set(records.map((s) => s.id));
  // The Run lists every Step outside a Loop. One missing was withheld.
  const secret = new Set(defs.map((s) => s.id).filter((id) => !listed.has(id)));
  let steps = records;
  let definition = defs;
  // Runs arrive several times a second, and most withhold nothing.
  if (secret.size || withholds(defs) || withholds(records)) {
    const all = allSteps(stepsOf(run));
    const collections = new Set(
      all
        .filter((s) => (s.parallel as Node["parallel"])?.steps)
        .map((s) => s.id),
    );
    const note: Change = (node, key) => {
      if (restricted(node)) secret.add(key);
      return node;
    };
    mapNodes(defs, collections, note);
    mapNodes(records, collections, note);
    // A withheld Loop takes its body with it.
    for (const step of all)
      if (secret.has(step.id))
        for (const { id } of allSteps([step])) secret.add(id);
    const mark: Change = (node, key, at) => {
      if (secret.has(key)) return { ...node, visibility: "restricted" };
      const next = { ...node };
      for (const field of ["dependsOn", "waitingFor"] as const)
        if (Array.isArray(node[field]))
          next[field] = node[field].map((d) =>
            secret.has(at + d.branchId)
              ? { ...d, branchId: "a restricted branch" }
              : d,
          );
      return next;
    };
    steps = mapNodes(records, collections, mark).filter((s) => !restricted(s));
    definition = mapNodes(defs, collections, mark);
  }
  const shown = new Set(steps.map((s) => s.id));
  const pending = run.authorization?.pending;
  const visible: Run = { ...run, steps: steps as unknown as Run["steps"] };
  if (hidden(run.snapshot)) visible.snapshot = undefined;
  else if (defs.length && definition !== defs)
    visible.snapshot = {
      ...run.snapshot,
      definition: { ...run.snapshot!.definition, steps: definition as never },
    };
  if (
    pending &&
    (restricted(pending) ||
      !shown.has(pending.stepId) ||
      secret.has(pending.call?.stepId ?? ""))
  )
    visible.authorization = undefined;
  if (run.loopPause && secret.has(run.loopPause.stepId))
    visible.loopPause = undefined;
  if (run.decisions)
    visible.decisions = run.decisions.filter(
      (decision) => !restricted(decision) && shown.has(decision.stepId),
    );
  return visible;
}

// A public event can reference a Step or Attempt whose visibility changed on
// reconnect. Apply the current authorization before building *any* client view.
export function visibleActivity(run: Run, events: Activity[]) {
  const steps = new Map(run.steps.map((s) => [s.id, s]));
  const secret = withheldIn(run);
  const shown = events.filter((e) => {
    if (e.runId !== run.id) return false;
    // A pass may not list a withheld Step.
    if (
      secret.size &&
      [e, ...(e.callPath ?? [])].some((at) => secret.has(at.stepId))
    )
      return false;
    let step = steps.get(e.stepId);
    if (!step) return false;
    function hidden(s: typeof step, number: number, iteration = 1) {
      if (!s) return false;
      const a = s.attempts.find(
        (a) => a.number === number && (a.iteration ?? 1) === iteration,
      );
      return restricted(s) || (a && restricted(a));
    }
    if (hidden(step, e.attempt, e.callPath?.length ? 1 : e.iteration))
      return false;
    for (const call of e.callPath ?? []) {
      const child: Run | undefined = step?.iterations?.[call.iteration - 1];
      if (child && restricted(child)) return false;
      step = child?.steps.find((s) => s.id === call.stepId);
      if (hidden(step, call.attempt)) return false;
    }
    if (e.branchId && step?.parallel) {
      const batch = step.parallel;
      if (restricted(batch)) return false;
      const branch = batch.branches.find((b) => b.id === e.branchId);
      if (
        branch &&
        (restricted(branch) ||
          hidden(
            branch.steps.find((s) => s.id === e.branchStepId),
            e.branchAttempt ?? 1,
          ))
      )
        return false;
    }
    return true;
  });
  if (!secret.size) return shown;
  // A route to a withheld Step was taken, but its words may name the Step.
  return shown.map((e) =>
    e.to && secret.has(e.to)
      ? { ...e, to: "a restricted Step", reason: undefined }
      : e,
  );
}
