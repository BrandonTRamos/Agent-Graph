// Run state drawn over the picture a person authored. Pure: no React and no
// service calls. present() places every card; this module only says what
// each card, line and Loop tag shows for one Run at one moment. Replay
// passes the Run rebuilt from the event prefix and that prefix, so nothing
// later than the selected time reaches the picture.
import { hidden, redact, restricted, type Visibility } from "../evidence.ts";
import { allSteps } from "../editor/definition.ts";
import type { Definition, Step as StepDef } from "../editor/definition";
import { project, reviews, verdict } from "../review.ts";
import type { Activity, Attempt, Run, Step } from "../service";
import {
  SUBTITLE_SIZE,
  tagWidth,
  textSpace,
  textWidth,
  type Card,
  words as spoken,
  type Picture,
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
  // Paused at its limit, waiting for a person to extend it.
  paused: boolean;
  // The shown pass routed back for another.
  looped: boolean;
  text: string;
  width: number;
}

export interface RunView {
  cards: Record<string, CardRun>;
  // Lines between finished cards, lines into a running card, and the
  // return a looped pass took.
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

// A Run reads its Steps by name. One with only an identifier such as
// `runTests` reads as "Run tests"; any other ID stays as written.
const title = (s: { id: string; name?: string }) =>
  s.name || (/^[a-z][a-zA-Z0-9_-]*$/.test(s.id) ? spoken(s.id) : s.id);

function clean(steps: StepDef[]): StepDef[] {
  return steps
    .filter((s) => !hidden(s))
    .map((s) => {
      const step = {
        ...s,
        name: title(s),
        next: s.next?.filter((r) => !hidden(r)),
      };
      // Runs stored before Loop bodies were inline repeat another file or
      // test a condition. Draw such a Loop as one card.
      if (s.loop && !Array.isArray(s.loop.steps)) delete step.loop;
      else if (s.loop) step.loop = { ...s.loop, steps: clean(s.loop.steps) };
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
  if (frozen?.steps && !hidden(frozen))
    return {
      definition: {
        ...(frozen as unknown as Definition),
        steps: clean(frozen.steps as unknown as StepDef[]),
      },
      synthetic: false,
    };
  const steps: StepDef[] = run.steps
    .filter((s) => !restricted(s))
    .map((s) => ({
      id: s.id,
      name: title(s),
      next: s.next?.filter((r) => !hidden(r)),
    }));
  if (!steps.some((s) => s.next?.length))
    steps.forEach((s, i) => {
      if (steps[i + 1]) s.next = [{ to: steps[i + 1].id }];
    });
  return {
    definition: {
      version: 1,
      name: run.workflow ?? run.title ?? "Workflow",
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
  path: PassPath;
}

export function locate(
  run: Run,
  loops: string[],
  id: string,
  passes: Passes,
): Place {
  let scope = run;
  const path: PassPath = [];
  for (const loop of loops) {
    const owner = scope.steps.find((s) => s.id === loop && !restricted(s));
    const done = owner?.iterations ?? [];
    const pass = choose(passes[loop], done.length);
    const child = done[pass - 1];
    if (!child || restricted(child))
      return { scope, step: undefined, reached: false, path };
    path.push({ stepId: loop, iteration: pass });
    scope = child;
  }
  return {
    scope,
    step: scope.steps.find((s) => s.id === id && !restricted(s)),
    reached: true,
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

// ---------------------------------------------------------------------------
// What a card says

export const latest = (step?: Step): Attempt | undefined =>
  step?.attempts.filter((a) => !restricted(a)).at(-1);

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

const words: Record<Status, string> = {
  running: "Running",
  succeeded: "Done",
  failed: "Failed",
  waiting: "Waiting",
  skipped: "Skipped",
  paused: "Paused",
  cancelled: "Cancelled",
  restricted: "Restricted",
};

// A finished Step tells its duration; any other its state in a word.
function timing(status: Status, attempt?: Attempt) {
  return (status === "succeeded" || status === "failed") &&
    attempt?.finishedAt != null
    ? duration(attempt.finishedAt - attempt.startedAt)
    : words[status];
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

const spaced = (text: string) =>
  text.replace(/([a-z0-9])([A-Z])/g, "$1 $2").toLowerCase();

// A Step its Run has not reached: waiting, or skipped once the Run ended.
const unreached = (scope: Run) => statusOf(scope, undefined);

function waitingFor(branch: Branch) {
  const first = branch.waitingFor[0];
  return first
    ? "Waiting for " +
        redact(first.branchId) +
        " · " +
        spaced(redact(first.milestone))
    : undefined;
}

function pathCard(card: Card, scope: Run, owner?: Step): CardRun {
  const batch = owner?.parallel;
  if (!batch || restricted(batch)) {
    const own = statusOf(scope, owner);
    const status = own === "running" ? "waiting" : own;
    return { status, note: words[status] };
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
    const blocked = waitingFor(branch);
    if (blocked) return { status: "waiting", note: blocked };
    const ended = ["succeeded", "failed", "cancelled"].includes(branch.status);
    return ended
      ? { status: "skipped", note: words.skipped }
      : { status: "waiting", note: words.waiting };
  };
  if (!card.stacked) {
    const branch = branches.find((b) => b.id === card.branch);
    if (branch) return one(branch);
    const status = unreached(scope);
    return { status, note: words[status] };
  }
  // One card stands for every item: count them.
  const all = branches.map(one);
  const count = (s: Status) => all.filter((c) => c.status === s).length;
  const done = count("succeeded");
  const status: Status = count("running")
    ? "running"
    : count("failed")
      ? "failed"
      : all.length && done === all.length
        ? "succeeded"
        : count("paused")
          ? "paused"
          : unreached(scope);
  return {
    status,
    note: all.length ? done + " of " + all.length + " done" : words[status],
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
  const older = olderSteps(run);
  const cards: Record<string, CardRun> = {};
  const places = new Map<string, Place>();
  const placeOf = (card: Card) => {
    const key = card.loops.join("/") + ">" + card.step;
    let place = places.get(key);
    if (!place) {
      place = locate(run, card.loops, card.step, passes);
      places.set(key, place);
    }
    return place;
  };
  // Review Rounds, once per review Step in its pass.
  const rounds = new Map<string, ReturnType<typeof project> | undefined>();
  const roundOf = (card: Card, place: Place) => {
    const key = card.loops.join("/") + ">" + card.step;
    if (!rounds.has(key)) {
      const attempt = latest(place.step);
      const stream = passEvents(events, place.path).filter(
        (e) =>
          e.stepId === card.step &&
          !e.branchId &&
          e.attempt === (attempt?.number ?? 1),
      );
      const start = reviews(stream).at(-1);
      rounds.set(key, start && project(start, stream));
    }
    return rounds.get(key);
  };

  for (const card of picture.cards) {
    if (card.role === "start") continue;
    const place = placeOf(card);
    const step = place.reached ? place.step : undefined;
    const attempt = latest(step);
    const status = statusOf(place.scope, step);
    const def = defs.get(card.step);
    let facts = synthetic ? "" : (older.get(card.step) ?? card.subtitle);
    // A Loop stored before bodies were inline draws as one card.
    if (facts === "Loop" && step?.iterations?.length) {
      const n = step.iterations.filter((c) => !restricted(c)).length;
      facts = n + (n === 1 ? " pass" : " passes");
    }
    if (card.role === "path") {
      cards[card.id] = pathCard(card, place.scope, step);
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
            ? round!.recovery
              ? { status: "waiting", note: "Retry scheduled" }
              : { status: "failed", note: words.failed }
            : row && !round!.finished && status === "running"
              ? row.timeline.length
                ? { status: "running", note: words.running }
                : { status: "waiting", note: words.waiting }
              : { status: waits, note: words[waits] };
        continue;
      }
      if (round?.result) {
        cards[card.id] = {
          status,
          note: verdict(round.result),
          verdict: round.result.verdict,
        };
        continue;
      }
      if (round) {
        const received = round.rows.filter((r) => r.report).length;
        const rule = card.subtitle.split(" · ")[0];
        cards[card.id] = {
          status: waits,
          note: line(
            card,
            rule,
            received +
              " of " +
              round.rows.length +
              (waits === "waiting" ? "" : " · " + words[waits]),
            true,
          ),
        };
        continue;
      }
      cards[card.id] = {
        status: waits,
        note: line(card, facts, timing(waits, attempt), stopped(waits)),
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
    // call waiting for approval.
    const held =
      run.status === "paused" &&
      status === "running" &&
      !card.loops.length &&
      (run.loopPause?.stepId === card.step ||
        (!!run.authorization?.pending &&
          !restricted(run.authorization.pending) &&
          run.authorization.pending.stepId === card.step));
    cards[card.id] = held
      ? {
          status: "paused",
          note: line(
            card,
            facts,
            run.loopPause?.stepId === card.step
              ? "Paused at limit"
              : "Waiting for approval",
            true,
          ),
        }
      : {
          status,
          note: line(card, facts, timing(status, attempt), stopped(status)),
        };
  }

  // Loops: the shown pass, its count and whether it routed back.
  const loops: Record<string, LoopRun> = {};
  const taken: string[] = [];
  for (const tag of picture.tags) {
    const id = tag.loop;
    const holder = picture.cards.find((c) => c.loops.includes(id));
    const outer = holder ? holder.loops.slice(0, holder.loops.indexOf(id)) : [];
    const place = locate(run, outer, id, passes);
    const owner = place.reached ? place.step : undefined;
    const count = (owner?.iterations ?? []).filter(
      (c) => !restricted(c),
    ).length;
    const pass = choose(passes[id], count);
    const limit = owner?.limit ?? defs.get(id)?.loop?.maxIterations ?? 5;
    const evaluated = passEvents(events, place.path).filter(
      (e) =>
        e.stepId === id && !e.callPath?.length && e.kind === "loopEvaluated",
    );
    const outcome = (k: number) =>
      evaluated.filter((e) => e.iteration === k).at(-1)?.outcome;
    const looped = pass > 0 && !!outcome(pass) && outcome(pass) !== "exit";
    const paused =
      run.status === "paused" &&
      ((outcome(count) === "pause" && evaluated.at(-1)?.iteration === count) ||
        run.loopPause?.stepId === id);
    const name = defs.get(id)?.name || id;
    const text = count
      ? name + " · " + pass + "/" + limit + (paused ? " · Paused" : "")
      : tag.text;
    loops[id] = {
      pass,
      passes: count,
      limit,
      paused,
      looped,
      text,
      width: text === tag.text ? tag.width : tagWidth(text),
    };
    if (!looped) continue;
    // The pass ended where it routed back: the card that finished last.
    const returns = picture.edges.filter(
      (e) => e.kind === "return" && e.id.endsWith(">" + id + ":return"),
    );
    let best: string | undefined;
    let when = -Infinity;
    for (const e of returns) {
      const from = picture.cards.find((c) => c.id === e.from);
      if (!from) continue;
      const at = latest(placeOf(from).reached ? placeOf(from).step : undefined);
      const end = at?.finishedAt ?? -Infinity;
      if (end > when) {
        when = end;
        best = e.id;
      }
    }
    if (best) taken.push(best);
  }

  // A line into a running card animates once its source is done.
  const hot = picture.edges
    .filter(
      (e) =>
        e.kind !== "return" &&
        e.kind !== "limit" &&
        cards[e.to]?.status === "running" &&
        (e.from === ":start" || cards[e.from]?.status === "succeeded"),
    )
    .map((e) => e.id);

  const done = picture.edges
    .filter(
      (e) =>
        e.kind !== "return" &&
        e.kind !== "limit" &&
        cards[e.to]?.status === "succeeded" &&
        (e.from === ":start" || cards[e.from]?.status === "succeeded"),
    )
    .map((e) => e.id);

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
