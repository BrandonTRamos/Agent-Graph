// Run state drawn over the picture a person authored. Pure: no React and no
// service calls. present() places every card; this module only says what
// each card, line and Loop tag shows for one Run at one moment. Replay
// passes the Run rebuilt from the event prefix and that prefix, so nothing
// later than the selected time reaches the picture.
//
// The picture shows only what the Run recorded. A line is lit because the
// service routed along it, never because both of its ends ran; where the
// evidence is missing the picture shows less.
import { hidden, redact, restricted, type Visibility } from "../evidence.ts";
import { allSteps } from "../editor/definition.ts";
import type { Definition, Route, Step as StepDef } from "../editor/definition";
import { project, reviews, verdict } from "../review.ts";
import type { Activity, Attempt, Run, Step } from "../service";
import {
  routesOf,
  SUBTITLE_SIZE,
  tagWidth,
  textSpace,
  textWidth,
  type Card,
  type Edge,
  words as spoken,
  type Picture,
  waits,
} from "./presentation.ts";

export type Status =
  | "running"
  | "succeeded"
  | "failed"
  | "waiting"
  | "skipped"
  | "paused"
  | "cancelled"
  | "restricted";

export interface CardRun {
  status: Status;
  // The second line: the card's facts and its timing, or a verdict.
  note: string;
  verdict?: "approve" | "requestChanges";
}

export interface LoopRun {
  // The pass the body cards show, the passes so far and the limit.
  pass: number;
  passes: number;
  limit: number;
  // A pass was chosen; without one the body follows the latest pass.
  pinned: boolean;
  // Paused at its limit, waiting for a person to extend it.
  paused: boolean;
  // The shown pass routed back for another.
  looped: boolean;
  // How each pass stands: its own Run's state.
  states: Status[];
  text: string;
  width: number;
}

export interface RunView {
  cards: Record<string, CardRun>;
  // Lines the Run took into a finished or waiting card, lines it took into
  // a running card, and the returns the shown passes took.
  done: string[];
  hot: string[];
  taken: string[];
  loops: Record<string, LoopRun>;
  complete: number;
  total: number;
}

// The pass chosen for each Loop. A Loop left out shows its latest pass.
export type Passes = Record<string, number>;

// Each enclosing Loop and the pass a card's state comes from.
export type PassPath = { stepId: string; iteration: number }[];

// ---------------------------------------------------------------------------
// The definition a Run draws
//
// The one place a Run's definition is made safe to draw: restricted values
// are dropped and credential-shaped text is masked before present() lays
// out a card, so titles, subtitles, labels, tooltips, tags and the
// inspector's descriptions all read the same safe text.

// A Run reads its Steps by name. One with only an identifier such as
// `runTests` reads as "Run tests"; any other ID stays as written.
const title = (s: { id: string; name?: string }) =>
  s.name || (/^[a-z][a-zA-Z0-9_-]*$/.test(s.id) ? spoken(s.id) : s.id);

const restrictedMark = { visibility: "restricted" as const };

// Strings inside a value, masked; objects marked restricted are dropped.
function masked(value: unknown): unknown {
  if (typeof value === "string") return redact(value);
  if (!value || typeof value !== "object") return value;
  if (hidden(value)) return restrictedMark;
  if (Array.isArray(value)) return value.map(masked);
  return Object.fromEntries(
    Object.entries(value).map(([k, v]) => [k, masked(v)]),
  );
}

function cleanRoute(route: Route): Route {
  const safe: Route = { ...route, to: route.to };
  if (route.metadata)
    if (hidden(route.metadata)) delete safe.metadata;
    else safe.metadata = masked(route.metadata) as Route["metadata"];
  // A condition the reader may not see still makes the route conditional.
  if (route.when && hidden(route.when)) {
    safe.when = { ref: "" };
    safe.metadata = { label: "Restricted" };
  } else if (route.when) safe.when = masked(route.when) as Route["when"];
  return safe;
}

function cleanParallel(value: unknown): unknown {
  if (!value || typeof value !== "object") return value;
  if (hidden(value)) return restrictedMark;
  const parallel = value as {
    steps?: StepDef[];
    branches?: (Visibility & { id: string; steps?: StepDef[] })[];
  };
  return {
    ...parallel,
    ...(parallel.steps && { steps: clean(parallel.steps) }),
    ...(parallel.branches && {
      branches: parallel.branches
        .filter((b) => !hidden(b))
        .map((b) => ({ ...b, id: redact(b.id), steps: clean(b.steps ?? []) })),
    }),
  };
}

function clean(steps: StepDef[]): StepDef[] {
  return steps
    .filter((s) => !hidden(s))
    .map((s) => {
      const step: StepDef = {
        ...s,
        name: redact(title(s)),
        next: s.next?.filter((r) => !hidden(r)).map(cleanRoute),
      };
      if (s.metadata)
        if (hidden(s.metadata)) delete step.metadata;
        else step.metadata = masked(s.metadata) as StepDef["metadata"];
      if (s.command)
        step.command = hidden(s.command)
          ? ({ ...restrictedMark, argv: [] } as never)
          : (masked(s.command) as StepDef["command"]);
      if (s.agent && hidden(s.agent))
        step.agent = { ...restrictedMark, provider: "", model: "", effort: "" };
      if (s.review)
        step.review = hidden(s.review)
          ? ({ ...restrictedMark, strategy: "" } as never)
          : {
              ...(masked(s.review) as NonNullable<StepDef["review"]>),
              // A hidden reviewer keeps its place in the row, unnamed.
              reviewers: Array.isArray(s.review.reviewers)
                ? s.review.reviewers.map((r) => (hidden(r) ? {} : masked(r)))
                : masked(s.review.reviewers),
            };
      if (s.github)
        step.github = (
          hidden(s.github) ? restrictedMark : masked(s.github)
        ) as never;
      if (s.typescript && hidden(s.typescript))
        step.typescript = restrictedMark as never;
      if (s.scriptFile) step.scriptFile = redact(s.scriptFile);
      if (s.parallel) step.parallel = cleanParallel(s.parallel);
      // Runs stored before Loop bodies were inline repeat another file or
      // test a condition. Draw such a Loop as one card.
      // A Loop whose whole body is withheld draws the same way.
      const body =
        s.loop && !hidden(s.loop) && Array.isArray(s.loop.steps)
          ? clean(s.loop.steps)
          : [];
      if (body.length) step.loop = { ...s.loop!, steps: body };
      else delete step.loop;
      return step;
    });
}

// A Review that names its reviewers or strategy by `{{ inputs.… }}` reads
// them from the Run's inputs, so each reviewer draws its own card.
function resolved(value: unknown, inputs: unknown) {
  const match =
    typeof value === "string" &&
    /^\s*\{\{\s*inputs\.([A-Za-z0-9_.]+)\s*\}\}\s*$/.exec(value);
  if (!match) return value;
  let at: unknown = inputs;
  for (const key of match[1].split(".")) {
    if (!at || typeof at !== "object" || hidden(at)) return value;
    at = (at as Record<string, unknown>)[key];
  }
  return at === undefined || hidden(at) ? value : at;
}

function withInputs(steps: StepDef[], inputs: unknown): StepDef[] {
  return steps.map((s) => {
    const step = { ...s };
    if (s.review && !hidden(s.review)) {
      const reviewers = resolved(s.review.reviewers, inputs);
      const strategy = resolved(s.review.strategy, inputs);
      step.review = {
        ...s.review,
        reviewers: Array.isArray(reviewers) ? reviewers : s.review.reviewers,
        strategy: typeof strategy === "string" ? strategy : s.review.strategy,
      };
    }
    if (s.loop && Array.isArray(s.loop.steps))
      step.loop = { ...s.loop, steps: withInputs(s.loop.steps, inputs) };
    return step;
  });
}

// The Workflow a Run executes, from its snapshot. A Watch frame without one
// draws its Steps in order, so even the oldest Runs open.
export function runDefinition(run: Run): {
  definition: Definition;
  synthetic: boolean;
} {
  const snapshot = hidden(run.snapshot) ? undefined : run.snapshot;
  const frozen = snapshot?.definition;
  if (frozen?.steps && !hidden(frozen)) {
    const inputs = hidden(snapshot?.inputs) ? undefined : snapshot?.inputs;
    const steps = withInputs(frozen.steps as unknown as StepDef[], inputs);
    return {
      definition: {
        ...(frozen as unknown as Definition),
        name: redact(frozen.name ?? ""),
        description: undefined,
        metadata: undefined,
        triggers: (frozen as unknown as Definition).triggers?.filter(
          (t) => !hidden(t),
        ),
        steps: clean(steps),
      },
      synthetic: false,
    };
  }
  const steps: StepDef[] = run.steps
    .filter((s) => !restricted(s))
    .map((s) => ({
      id: s.id,
      name: redact(title(s)),
      next: s.next?.filter((r) => !hidden(r)).map(cleanRoute),
    }));
  if (!steps.some((s) => s.next?.length))
    steps.forEach((s, i) => {
      if (steps[i + 1]) s.next = [{ to: steps[i + 1].id }];
    });
  return {
    definition: {
      version: 1,
      name: redact(run.workflow ?? run.title ?? "Workflow"),
      inputs: { type: "object", properties: {} },
      steps,
    },
    synthetic: true,
  };
}

// ---------------------------------------------------------------------------
// Finding a Step in the selected passes

export function choose(wanted: number | undefined, count: number) {
  return count ? Math.min(Math.max(1, wanted ?? count), count) : 0;
}

export interface Place {
  // The Run or Loop pass that holds the Step.
  scope: Run;
  step?: Step;
  // Every enclosing Loop has the chosen pass.
  reached: boolean;
  // Every enclosing Loop shows its latest pass.
  latest: boolean;
  path: PassPath;
}

export function locate(
  run: Run,
  loops: string[],
  id: string,
  passes: Passes,
): Place {
  let scope = run;
  let latest = true;
  const path: PassPath = [];
  for (const loop of loops) {
    const owner = scope.steps.find((s) => s.id === loop && !restricted(s));
    const done = owner?.iterations ?? [];
    const pass = choose(passes[loop], done.length);
    const child = done[pass - 1];
    if (!child || restricted(child))
      return { scope, step: undefined, reached: false, latest, path };
    latest &&= pass === done.length;
    path.push({ stepId: loop, iteration: pass });
    scope = child;
  }
  return {
    scope,
    step: scope.steps.find((s) => s.id === id && !restricted(s)),
    reached: true,
    latest,
    path,
  };
}

// Events of one pass, addressed to the Step inside it. A pass event names
// the Loop as its Step and lists the inner Steps in its call path.
export function passEvents(events: Activity[], path: PassPath): Activity[] {
  if (!path.length) return events;
  return events.flatMap((e) => {
    const calls = e.callPath ?? [];
    if (calls.length < path.length) return [];
    for (let i = 0; i < path.length; i++)
      if (
        (i ? calls[i - 1].stepId : e.stepId) !== path[i].stepId ||
        calls[i].iteration !== path[i].iteration
      )
        return [];
    const leaf = calls[path.length - 1];
    const rest = calls.slice(path.length);
    return [
      {
        ...e,
        stepId: leaf.stepId,
        attempt: leaf.attempt,
        callPath: rest.length ? rest : undefined,
      },
    ];
  });
}

// The card an event belongs to, and the passes that show it.
export function eventPlace(e: Activity): { step: string; passes: Passes } {
  const passes: Passes = {};
  let step = e.stepId;
  for (const call of e.callPath ?? []) {
    passes[step] = call.iteration;
    step = call.stepId;
  }
  return { step, passes };
}

// The passes the picture shows. Live keeps the reader's own choices. Replay
// derives its choice from the event it stands on at every seek, then adds
// any pass picked at that event; it never inherits a choice from another
// event or from Live.
export function shownPasses(
  live: Passes,
  cursor?: Activity,
  picked?: { seq: number; passes: Passes },
): Passes {
  if (!cursor) return live;
  const { step, passes } = eventPlace(cursor);
  // A Loop's decision about a pass shows that pass.
  if (cursor.kind === "loopEvaluated" && cursor.iteration != null)
    passes[step] = cursor.iteration;
  return {
    ...passes,
    ...(picked?.seq === cursor.seq ? picked.passes : {}),
  };
}

// ---------------------------------------------------------------------------
// What a card says

export const latest = (step?: Step): Attempt | undefined =>
  step?.attempts.filter((a) => !restricted(a)).at(-1);

// A Step's state in its Run or pass. One the Run never reached waits while
// the Run goes on and is skipped once it ended.
export function statusOf(scope: Run, step?: Step): Status {
  const attempt = latest(step);
  if (attempt) return attempt.status;
  if (step?.status) return step.status;
  if (step?.attempts.length) return "restricted";
  return ["succeeded", "failed"].includes(scope.status)
    ? "skipped"
    : scope.status === "cancelled"
      ? "cancelled"
      : "waiting";
}

export function duration(ms: number) {
  const s = Math.max(0, Math.round(ms / 1000));
  if (s < 60) return s + "s";
  const m = Math.floor(s / 60);
  if (m < 60) return m + "m " + (s % 60) + "s";
  return Math.floor(m / 60) + "h " + (m % 60) + "m";
}

export const words: Record<Status, string> = {
  running: "Running",
  succeeded: "Done",
  failed: "Failed",
  waiting: "Waiting",
  skipped: "Skipped",
  paused: "Paused",
  cancelled: "Cancelled",
  restricted: "Restricted",
};

// The status its mark stands for, unless the note already says it.
export const unsaid = ({ status, note }: CardRun) =>
  note.split(" · ").some((part) => part.startsWith(words[status]))
    ? undefined
    : status[0].toUpperCase() + status.slice(1);

// A finished Step tells its duration; any other its state in a word. A
// failed one says so in words too.
function timing(status: Status, attempt?: Attempt) {
  const took =
    attempt?.finishedAt != null
      ? duration(attempt.finishedAt - attempt.startedAt)
      : undefined;
  if (status === "succeeded" && took) return took;
  if (status === "failed" && took) return words.failed + " · " + took;
  return words[status];
}

// The facts the editor shows, then the state. When both do not fit, the
// facts stay: the status mark already tells a plain state. A state the mark
// cannot tell, such as a count or what a path waits for, wins instead, and
// so does a state that stopped the Step.
const stopped = (status: Status) =>
  ["failed", "skipped", "cancelled", "paused"].includes(status);
function line(card: Card, facts: string, state: string, telling = false) {
  const both = facts ? facts + " · " + state : state;
  if (textWidth(both, SUBTITLE_SIZE) <= textSpace(card)) return both;
  return telling || !facts ? state : facts;
}

interface Branch {
  id: string;
  status: string;
  current: number;
  waitingFor: { branchId: string; milestone: string }[];
  steps: Step[];
}

type Batch = NonNullable<Step["parallel"]> & {
  // Replay could not learn every path: counts have no total.
  partial?: boolean;
};

// A Step its Run has not reached: waiting, or skipped once the Run ended.
const unreached = (scope: Run) => statusOf(scope, undefined);

// Steps drawn in their listed order tell no routes: the order is a guess.
export const guessed = (run: Run, synthetic: boolean) =>
  synthetic && !run.steps.some((s) => s.next?.length);

// The Steps beside each Step that route to it.
export type Sources = Map<string, StepDef[]>;
function sourcesOf(steps: StepDef[], sources: Sources = new Map()) {
  const beside = new Set(steps.map((s) => s.id));
  for (const id of beside) sources.set(id, []);
  for (const s of steps) {
    // A pass routing back to its Loop is not what the Loop waits for.
    for (const to of new Set(routesOf(s).map((hop) => hop.to)))
      if (beside.has(to)) sources.get(to)!.push(s);
    sourcesOf(s.loop?.steps ?? [], sources);
  }
  return sources;
}
export const recordedSources = (
  run: Run,
  { definition, synthetic }: { definition: Definition; synthetic: boolean },
) => (guessed(run, synthetic) ? undefined : sourcesOf(definition.steps));

// What a Step the Run has not reached waits for: the reason on record, or the
// unfinished Steps that route to it. The first Step of a Loop Body waits for
// what its Loop does. Undefined when the Run does not tell.
export function waitingFor(
  run: Run,
  sources: Sources | undefined,
  loops: string[],
  id: string,
  placeOf: (loops: string[], id: string) => Place,
): string | undefined {
  const { step } = placeOf(loops, id);
  const recorded = latest(step)?.reason ?? step?.reason;
  if (recorded) return redact(recorded);
  if (!sources) return;
  const before = sources.get(id) ?? [];
  if (!before.length)
    return loops.length
      ? waitingFor(run, sources, loops.slice(0, -1), loops.at(-1)!, placeOf)
      : run.steps[0]?.id === id
        ? waits.start
        : undefined;
  const names = before
    .filter(({ id }) => {
      const { scope, step } = placeOf(loops, id);
      return ["waiting", "running", "paused"].includes(statusOf(scope, step));
    })
    .map((s) => s.name || s.id);
  return names.length ? "Waiting for " + names.join(" or ") : undefined;
}

// What a reviewer that has not started waits for in a running Review Round.
function reviewerWait(
  round: ReturnType<typeof project>,
  index: number,
  titleOf: (index: number) => string | undefined,
) {
  const reported = (i: number) =>
    round.rows.some((r) => r.index === i && r.report);
  if (index === 2 && !(reported(0) && reported(1)))
    return "Waiting for both reviews";
  const before = round.round.strategy.startsWith("sequential") && index > 0;
  const title = before && !reported(index - 1) && titleOf(index - 1);
  return title ? "Waiting for " + title : waits.start;
}

// Why a path has not started: the milestone it waits for, or a free slot.
export function pathWait(
  branch: Branch,
  batch: Batch,
  run: Run,
): string | undefined {
  const first = branch.waitingFor[0];
  if (first) return redact(waits.milestone(first.branchId, first.milestone));
  if (branch.status === "ready")
    return run.status !== "running"
      ? waits.paused
      : batch.concurrency
        ? waits.capacity
        : waits.start;
}

function pathCard(
  card: Card,
  scope: Run,
  run: Run,
  owner?: Step,
  wait: string = words.waiting,
): CardRun {
  const say = (status: Status) => (status === "waiting" ? wait : words[status]);
  const batch = owner?.parallel as Batch | undefined;
  if (!batch || restricted(batch)) {
    const own = statusOf(scope, owner);
    const status = own === "running" ? "waiting" : own;
    return { status, note: say(status) };
  }
  const branches = (batch.branches as Branch[]).filter(
    (b) => !restricted(b as Visibility),
  );
  const one = (branch: Branch): CardRun => {
    const inner = branch.steps.find(
      (s) => s.id === card.inner && !restricted(s),
    );
    const attempt = latest(inner);
    if (attempt)
      return { status: attempt.status, note: timing(attempt.status, attempt) };
    const index = branch.steps.findIndex((s) => s.id === card.inner);
    // Only the path's next Step waits for its turn; later ones wait for it.
    const next = index < 0 || index === branch.current;
    const wait = next && pathWait(branch, batch, run);
    if (wait) return { status: "waiting", note: wait };
    const ended = ["succeeded", "failed", "cancelled"].includes(branch.status);
    return ended
      ? { status: "skipped", note: words.skipped }
      : { status: "waiting", note: words.waiting };
  };
  if (!card.stacked) {
    const branch = branches.find((b) => b.id === card.branch);
    if (branch) return one(branch);
    const status = unreached(scope);
    return { status, note: say(status) };
  }
  // One card stands for every item: count them.
  const all = branches.map(one);
  const count = (s: Status) => all.filter((c) => c.status === s).length;
  const done = count("succeeded");
  const own = statusOf(scope, owner);
  const finished = batch.partial
    ? own === "succeeded" && done === all.length
    : all.length > 0 && done === all.length;
  const status: Status = count("running")
    ? "running"
    : count("failed")
      ? "failed"
      : finished
        ? "succeeded"
        : count("paused")
          ? "paused"
          : unreached(scope);
  return {
    status,
    note: !all.length
      ? say(status)
      : batch.partial
        ? done + " done"
        : done + " of " + all.length + " done",
  };
}

// The Loops and calls stored before bodies were inline, which clean() draws
// as plain cards: each Step's facts.
function olderSteps(run: Run) {
  const facts = new Map<string, string>();
  const walk = (value: unknown) => {
    if (!value || typeof value !== "object" || hidden(value)) return;
    if (Array.isArray(value)) return value.forEach(walk);
    const step = value as {
      id?: unknown;
      loop?: { steps?: unknown };
      subworkflow?: { file?: unknown };
    };
    if (typeof step.id === "string") {
      const file = step.subworkflow?.file;
      if (typeof file === "string")
        facts.set(
          step.id,
          "Calls " + redact(file.replace(/\.workflow\.json$/, "")),
        );
      if (step.loop && !step.loop.steps) facts.set(step.id, "Loop");
    }
    Object.values(value).forEach(walk);
  };
  walk(run.snapshot?.definition?.steps);
  return facts;
}

// The approval the Run waits on: the last request no decision answered.
export function awaiting(events: Activity[]) {
  let pending: Activity | undefined;
  for (const e of events) {
    if (restricted(e)) continue;
    if (e.kind === "approvalRequested") pending = e;
    else if (
      !e.callPath?.length &&
      !e.branchId &&
      ["approved", "rejected", "cancelled", "failed", "succeeded"].includes(
        e.kind,
      )
    )
      pending = undefined;
  }
  return pending;
}

// A route event and the Loop decision before it: was it the limit fallback?
function viaLimit(scope: Activity[], index: number, loop: string) {
  for (let i = index - 1; i >= 0; i--) {
    const e = scope[i];
    if (e.kind === "loopEvaluated" && e.stepId === loop && !e.callPath?.length)
      return e.outcome === "fallback";
  }
  return false;
}

const reached = (status?: Status) =>
  !!status && !["waiting", "skipped", "restricted"].includes(status);

// ---------------------------------------------------------------------------
// The overlay

export function overlay(
  picture: Picture,
  definition: Definition,
  run: Run,
  events: Activity[],
  passes: Passes,
  synthetic = false,
): RunView {
  const defs = new Map(allSteps(definition.steps).map((s) => [s.id, s]));
  const sources = recordedSources(run, { definition, synthetic });
  const older = olderSteps(run);
  const cards: Record<string, CardRun> = {};
  const places = new Map<string, Place>();
  const placeOf = (loops: string[], id: string) => {
    const key = loops.join("/") + ">" + id;
    let place = places.get(key);
    if (!place) {
      place = locate(run, loops, id, passes);
      places.set(key, place);
    }
    return place;
  };
  // The events of one pass, addressed to the Steps in it.
  const scopes = new Map<string, Activity[] | undefined>();
  const eventsIn = (loops: string[]) => {
    const key = loops.join("/");
    if (!scopes.has(key)) {
      const place = placeOf(loops, "");
      scopes.set(
        key,
        place.reached
          ? passEvents(events, place.path).filter((e) => !restricted(e))
          : undefined,
      );
    }
    return scopes.get(key);
  };
  // Review Rounds, once per review Step in its pass.
  const rounds = new Map<string, ReturnType<typeof project> | undefined>();
  const roundOf = (card: Card, place: Place) => {
    const key = card.loops.join("/") + ">" + card.step;
    if (!rounds.has(key)) {
      const attempt = latest(place.step);
      const stream = (eventsIn(card.loops) ?? []).filter(
        (e) =>
          e.stepId === card.step &&
          !e.branchId &&
          !e.callPath?.length &&
          e.attempt === (attempt?.number ?? 1),
      );
      const start = reviews(stream).at(-1);
      rounds.set(key, start && project(start, stream));
    }
    return rounds.get(key);
  };
  // The approval the Run is paused for, and the card it holds: the
  // deepest Step on its call path that the picture draws. A call stored
  // before Loops were inline draws as one card.
  const gate = run.status === "paused" ? awaiting(events) : undefined;
  let gated: { step: string; passes: Passes } | undefined;
  if (gate) {
    const level = { step: gate.stepId, passes: {} as Passes };
    const levels = [{ ...level }];
    for (const call of gate.callPath ?? []) {
      level.passes = { ...level.passes, [level.step]: call.iteration };
      level.step = call.stepId;
      levels.push({ ...level });
    }
    gated = levels
      .reverse()
      .find((l) =>
        picture.cards.some(
          (c) =>
            c.step === l.step &&
            c.loops.length === Object.keys(l.passes).length,
        ),
      );
  }
  const holds = (card: Card, place: Place) =>
    !!gated &&
    gated.step === card.step &&
    place.reached &&
    card.loops.length === Object.keys(gated.passes).length &&
    place.path.every((p) => gated.passes[p.stepId] === p.iteration);

  for (const card of picture.cards) {
    if (card.role === "start") continue;
    const place = placeOf(card.loops, card.step);
    const step = place.reached ? place.step : undefined;
    const attempt = latest(step);
    const status = statusOf(place.scope, step);
    const def = defs.get(card.step);
    const wait =
      status === "waiting"
        ? waitingFor(run, sources, card.loops, card.step, placeOf)
        : undefined;
    let facts = synthetic ? "" : (older.get(card.step) ?? card.subtitle);
    // A Loop stored before bodies were inline draws as one card.
    if (facts === "Loop" && step?.iterations?.length) {
      const n = step.iterations.filter((c) => !restricted(c)).length;
      facts = n + (n === 1 ? " pass" : " passes");
    }
    if (card.role === "path") {
      cards[card.id] = pathCard(card, place.scope, run, step, wait);
      continue;
    }
    if (card.role === "reviewer" || (card.role === "decision" && def?.review)) {
      const round = roundOf(card, place);
      const waits: Status = status === "running" ? "waiting" : status;
      if (card.role === "reviewer") {
        const row = round?.rows.find((r) => r.index === card.reviewer);
        cards[card.id] = row?.report
          ? {
              status: "succeeded",
              note: verdict(row.report),
              verdict: row.report.verdict,
            }
          : row?.error
            ? // Only a scheduled retry runs this reviewer again.
              round!.retry &&
              status === "failed" &&
              !["failed", "cancelled", "succeeded"].includes(run.status)
              ? { status: "waiting", note: "Retry scheduled" }
              : { status: "failed", note: words.failed }
            : row && !round!.finished && status === "running"
              ? row.timeline.length
                ? { status: "running", note: words.running }
                : {
                    status: "waiting",
                    note: reviewerWait(
                      round!,
                      row.index,
                      (i) =>
                        picture.cards.find(
                          (c) => c.step === card.step && c.reviewer === i,
                        )?.title,
                    ),
                  }
              : { status: waits, note: wait ?? words[waits] };
        continue;
      }
      const received = round
        ? round.rows.filter((r) => r.report).length + " of " + round.rows.length
        : "";
      if (round?.result) {
        cards[card.id] = {
          status,
          note: line(card, verdict(round.result), received),
          verdict: round.result.verdict,
        };
        continue;
      }
      if (round) {
        const rule = card.subtitle.split(" · ")[0];
        cards[card.id] = {
          status: waits,
          note: line(
            card,
            rule,
            received +
              (waits === "waiting" ? " reviews" : " · " + words[waits]),
            true,
          ),
        };
        continue;
      }
      cards[card.id] = {
        status: waits,
        note: line(
          card,
          facts,
          wait ?? timing(waits, attempt),
          !!wait || stopped(waits),
        ),
      };
      continue;
    }
    if (card.role === "parallel" && status === "running" && step?.parallel) {
      const batch = step.parallel;
      if (!restricted(batch)) {
        const active = (batch.branches as Branch[]).filter(
          (b) => !restricted(b as Visibility) && b.status === "running",
        ).length;
        cards[card.id] = {
          status,
          note: line(
            card,
            facts,
            batch.concurrency
              ? active + " / " + batch.concurrency + " active"
              : active + " active",
            true,
          ),
        };
        continue;
      }
    }
    // A paused Run names the Step it waits on: a Loop at its limit or a
    // Step waiting for approval.
    const approval = gate
      ? holds(card, place)
      : run.status === "paused" &&
        !card.loops.length &&
        !!run.authorization?.pending &&
        !restricted(run.authorization.pending) &&
        run.authorization.pending.stepId === card.step;
    const limit =
      run.status === "paused" &&
      !card.loops.length &&
      run.loopPause?.stepId === card.step;
    cards[card.id] =
      (approval && status !== "succeeded" && status !== "failed") ||
      (limit && status === "running")
        ? {
            status: "paused",
            note: line(
              card,
              facts,
              limit ? "Paused at limit" : "Waiting for approval",
              true,
            ),
          }
        : {
            status,
            note: line(
              card,
              facts,
              wait ?? timing(status, attempt),
              !!wait || stopped(status),
            ),
          };
  }

  // Loops: the shown pass, the passes so far, and how each stands.
  const loops: Record<string, LoopRun> = {};
  for (const tag of picture.tags) {
    const id = tag.loop;
    const holder = picture.cards.find((c) => c.loops.includes(id));
    const outer = holder ? holder.loops.slice(0, holder.loops.indexOf(id)) : [];
    const place = placeOf(outer, id);
    const owner = place.reached ? place.step : undefined;
    const runs = (owner?.iterations ?? []).filter((c) => !restricted(c));
    const count = runs.length;
    const pass = choose(passes[id], count);
    const limit = owner?.limit ?? defs.get(id)?.loop?.maxIterations ?? 5;
    const body = eventsIn([...outer, id]);
    const looped =
      pass > 0 &&
      !!body?.some(
        (e) => e.kind === "routed" && !e.callPath?.length && e.to === id,
      );
    const paused =
      run.status === "paused" &&
      run.loopPause?.stepId === id &&
      place.reached &&
      place.latest;
    const name = defs.get(id)?.name || id;
    // Passes run against the limit, then the pass shown when it is not
    // the latest.
    const text = count
      ? name +
        " · " +
        count +
        "/" +
        limit +
        (pass < count ? " · Pass " + pass : "") +
        (paused ? " · Paused" : "")
      : tag.text;
    loops[id] = {
      pass,
      passes: count,
      limit,
      pinned: passes[id] !== undefined,
      paused,
      looped,
      states: runs.map((r) => r.status as Status),
      text,
      width: text === tag.text ? tag.width : tagWidth(text),
    };
  }

  // Lines. A route lights only when the service routed along it in the
  // shown pass. Runs recorded before routes were evented light a line only
  // where no other way existed.
  const routedAtAll = events.some((e) => e.kind === "routed");
  const limits = new Set(
    picture.edges
      .filter((e) => e.kind === "limit")
      .map((e) => e.step + ">" + e.route),
  );
  const roles = new Map(picture.cards.map((c) => [c.id, c.role]));
  const done: string[] = [];
  const hot: string[] = [];
  const taken: string[] = [];
  const light = (e: Edge, target?: CardRun) => {
    if (target?.status === "running") hot.push(e.id);
    else done.push(e.id);
  };
  const tookRoute = (e: Edge) => {
    const scope = eventsIn(e.loops);
    if (!scope) return false;
    if (!routedAtAll) {
      // Older Runs: only a Step's sole, unconditional route.
      if (synthetic || e.kind === "return" || e.kind === "limit") return false;
      const hops = routesOf(defs.get(e.step) ?? { id: e.step });
      return (
        hops.length === 1 &&
        !hops[0].when &&
        cards[e.from]?.status === "succeeded" &&
        reached(cards[e.to]?.status)
      );
    }
    const limit = e.kind === "limit";
    const shared = !limit && limits.has(e.step + ">" + e.route);
    return scope.some(
      (r, i) =>
        r.kind === "routed" &&
        !r.callPath?.length &&
        !r.branchId &&
        r.stepId === e.step &&
        r.to === e.route &&
        (limit
          ? viaLimit(scope, i, e.step)
          : !shared || !viaLimit(scope, i, e.step)),
    );
  };
  for (const e of picture.edges) {
    const target = cards[e.to];
    if (e.route !== undefined) {
      if (!tookRoute(e)) continue;
      if (e.kind === "return") taken.push(e.id);
      else light(e, target);
      continue;
    }
    // Lines inside a Step: a reviewer's verdict reaches the decision, and
    // a path's Step starts only from the one before it.
    const source = cards[e.from];
    if (source && roles.get(e.from) === "reviewer") {
      if (source.verdict) done.push(e.id);
      continue;
    }
    if (reached(target?.status)) light(e, target);
  }

  const counted = Object.values(cards);
  return {
    cards,
    done,
    hot,
    taken,
    loops,
    complete: counted.filter((c) => c.status === "succeeded").length,
    total: counted.length,
  };
}

// The picture as drawn over a Run: Loop tags take their Run text's width, and
// the bounds grow to hold them, so Fit, reveal and the overflow arrows
// measure what the reader sees.
export function measured(picture: Picture, loops?: Record<string, LoopRun>) {
  if (!loops) return picture;
  let right = picture.bounds.x + picture.bounds.width;
  let changed = false;
  const tags = picture.tags.map((tag) => {
    const width = loops[tag.loop]?.width ?? tag.width;
    if (width === tag.width) return tag;
    changed = true;
    right = Math.max(right, tag.x + width);
    return { ...tag, width };
  });
  if (!changed) return picture;
  return {
    ...picture,
    tags,
    bounds: { ...picture.bounds, width: right - picture.bounds.x },
  };
}
