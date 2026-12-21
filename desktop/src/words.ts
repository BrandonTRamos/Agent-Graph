// What a Run is doing, in words a person would use. Pure: no React and no
// service calls. Every sentence reads the picture's own state from overlay()
// and the visible event prefix, so the dashboard, the Run page and Replay
// tell the same story, and nothing a reader may not see reaches a sentence.
// Where the Run did not record a detail, the sentence leaves it out.
import { approvalWords } from "./approvalWords.ts";
import { allSteps } from "./editor/definition.ts";
import type { Definition, Step as StepDef } from "./editor/definition";
import { hidden, redact, restricted, visibleActivity } from "./evidence.ts";
import { project, reviews } from "./review.ts";
import {
  awaiting,
  duration,
  eventPlace,
  latest,
  overlay,
  passEvents,
  runDefinition,
  type PassPath,
  type RunView,
} from "./canvas/runState.ts";
import {
  present,
  words as spoken,
  type Picture,
} from "./canvas/presentation.ts";
import type { Activity, Attempt, Run, Step } from "./service";

export interface RunWords {
  // One sentence: what the Run is doing, waits for or ended with.
  activity: string;
  // The pass of a repeating Loop, its limit and why it was sent back.
  pass?: string;
}

// ---------------------------------------------------------------------------
// The picture of a Run

export interface Drawing {
  shape: string;
  definition: Definition;
  synthetic: boolean;
  picture: Picture;
}

// Layout is the costly part and depends only on the definition: a Run that
// only moved on keeps the picture it had.
export function draw(run: Run, kept?: Drawing): Drawing {
  const shape = JSON.stringify([
    run.snapshot?.definition ?? run.steps.map((s) => [s.id, s.name, s.next]),
    hidden(run.snapshot),
    run.snapshot?.inputs,
  ]);
  if (kept?.shape === shape) return kept;
  const drawn = runDefinition(run);
  return { shape, ...drawn, picture: present(drawn.definition) };
}

// ---------------------------------------------------------------------------
// Progress

// Something in the Run is withheld from the reader, so no total is honest.
function withheld(run: Run): boolean {
  return run.steps.some(
    (s) =>
      restricted(s) ||
      s.attempts.some(restricted) ||
      (s.parallel &&
        (restricted(s.parallel) || s.parallel.branches.some(restricted))) ||
      s.iterations?.some((pass) => restricted(pass) || withheld(pass)),
  );
}

// `view` draws the latest passes: an older pass on screen does not change
// how far the Run has come.
export function progress(
  run: Run,
  { definition, synthetic }: Pick<Drawing, "definition" | "synthetic">,
  view: RunView,
) {
  const known =
    !synthetic &&
    !withheld(run) &&
    // Watch drops a restricted Step from the Run, not from its snapshot.
    definition.steps.every((d) => run.steps.some((s) => s.id === d.id));
  if (known) return `${view.complete} of ${view.total} steps done`;
  return view.complete + (view.complete === 1 ? " step done" : " steps done");
}

// ---------------------------------------------------------------------------
// Sentences

const list = (names: string[], more = "") =>
  names.length > 3
    ? `${names.slice(0, 2).join(", ")} and ${names.length - 2} more${more}`
    : names.length > 1
      ? names.slice(0, -1).join(", ") + " and " + names.at(-1)
      : (names[0] ?? "");

// The first line of recorded text, ended as a sentence. Masked before it is
// cut, so a cut never uncovers half a credential.
function brief(text?: string) {
  const line = redact(text ?? "")
    .split("\n")
    .map((l) => l.trim())
    .find(Boolean);
  if (!line) return "";
  if (line.length > 160) return line.slice(0, 159).trimEnd() + "…";
  return /[.!?…]$/.test(line) ? line : line + ".";
}
const because = (text?: string) => {
  const reason = brief(text);
  return reason && " " + reason;
};

const namesOf = (definition: Definition) =>
  new Map(allSteps(definition.steps).map((s) => [s.id, s]));
type Names = Map<string, StepDef>;

// The question a paused Run asks, as its approval panel words it.
export function question(run: Run, events: Activity[] = []) {
  if (run.authorization?.pending && restricted(run.authorization.pending))
    return;
  let asking = run;
  if (!run.authorization?.pending) {
    // Replay knows only the request.
    const event = run.status === "paused" ? awaiting(events) : undefined;
    if (!event) return;
    const call = event.callPath?.at(-1);
    asking = {
      ...run,
      authorization: {
        pending: { kind: event.scope ?? "gate", stepId: event.stepId, call },
      } as unknown as Run["authorization"],
    };
    asking.authorization!.pending!.changes = [];
  }
  const { stepId, call } = asking.authorization!.pending!;
  const id = call?.stepId ?? stepId;
  // A Step the snapshot withholds is not named by its ID either.
  const steps = (run.snapshot?.definition.steps ?? []) as unknown as StepDef[];
  if (
    allSteps(steps).some((s) => s.id === id) &&
    !namesOf(runDefinition(run).definition).has(id)
  )
    return "Approve or reject?";
  return approvalWords(asking)?.question;
}
export const deciding = (what: string) =>
  "Waiting for your decision: " + brief(what);

// A Step where the Run stands, in the latest pass of each Loop around it.
interface At {
  step: Step;
  def: StepDef;
  attempt: Attempt;
  path: PassPath;
}

// The deepest visible Steps whose latest Attempt matches.
function stepsAt(
  scope: Run,
  names: Names,
  matches: (attempt: Attempt) => boolean,
  path: PassPath = [],
): At[] {
  return scope.steps.flatMap((step) => {
    const def = names.get(step.id);
    const attempt = latest(step);
    if (restricted(step) || !def || !attempt || !matches(attempt)) return [];
    const iteration = step.iterations?.length ?? 0;
    const pass = step.iterations?.at(-1);
    const inner =
      pass && !restricted(pass)
        ? stepsAt(pass, names, matches, [
            ...path,
            { stepId: step.id, iteration },
          ])
        : [];
    return inner.length ? inner : [{ step, def, attempt, path }];
  });
}

const retrying = ({ status, recovery }: Attempt) =>
  status === "failed" &&
  !!recovery &&
  !restricted(recovery) &&
  recovery.retryAt != null;

// Who reviews now, and what the others already said.
function reviewing(at: At, names: Names, { picture, view }: Drawn) {
  const cards = picture.cards.filter(
    (c) => c.step === at.step.id && c.role === "reviewer",
  );
  const who = (matches: (state: RunView["cards"][string]) => boolean) =>
    cards
      .filter((c) => matches(view.cards[c.id]))
      .map((c) => c.title.replace(/ review$/, ""));
  const active = who((c) => c.status === "running");
  if (!active.length) return;
  // Only a Loop named Fix says that what it reviews is a fix.
  const loop = names.get(at.path.at(-1)?.stepId ?? "");
  const what = loop?.name === "Fix" ? "the fix" : "the changes";
  const said = (verdict: string, words: string) => {
    const those = who((c) => c.verdict === verdict);
    return those.length ? `; ${list(those)} ${words}` : "";
  };
  return (
    list(active) +
    (active.length > 1 ? " are" : " is") +
    " reviewing " +
    what +
    said("approve", "approved") +
    said("requestChanges", "requested changes") +
    "."
  );
}

function running(run: Run, names: Names, drawn: Drawn) {
  const steps = stepsAt(
    run,
    names,
    (a) => a.status === "running" || retrying(a),
  );
  const plain: string[] = [];
  const said: string[] = [];
  for (const at of steps) {
    const { step, def, attempt } = at;
    const name = def.name!;
    const review = reviewing(at, names, drawn);
    const session = hidden(attempt.session) ? undefined : attempt.session;
    const batch = step.parallel;
    const branches =
      batch && !restricted(batch)
        ? batch.branches.filter((b) => !restricted(b))
        : [];
    const active = branches.filter((b) => b.status === "running").length;
    if (attempt.status === "failed") said.push(`Waiting to retry ${name}.`);
    else if (review) said.push(review);
    else if (session?.request) said.push(`${name} is waiting for your reply.`);
    else if (active)
      said.push(
        `${name} is running ${active} ` +
          (batch!.partial || branches.length < batch!.branches.length
            ? active === 1
              ? "branch."
              : "branches."
            : `of ${branches.length} branches.`),
      );
    else if (def.waitSeconds || (run.seconds && attempt.dueAt))
      said.push("Waiting for the timer to finish.");
    else plain.push(name);
  }
  if (plain.length) said.push(`Running ${list(plain, " Steps")}.`);
  return said.join(" ") || "Running.";
}

// An earlier failure may have been repaired: the last one counts.
const lastFailed = (run: Run, names: Names): At | undefined =>
  stepsAt(run, names, (a) => a.status === "failed").sort(
    (a, b) => (b.attempt.finishedAt ?? 0) - (a.attempt.finishedAt ?? 0),
  )[0];

function paused(run: Run, events: Activity[], names: Names) {
  const asked =
    question(run, events) ?? run.decisions?.find((d) => !restricted(d))?.title;
  if (asked) return deciding(asked);
  const limit = run.loopPause;
  if (limit) {
    const loop = names.get(limit.stepId)?.name ?? "A Loop";
    const passes = limit.limit === 1 ? "pass" : "passes";
    return `${loop} reached its limit of ${limit.limit} ${passes}. Extend it or cancel the Run.`;
  }
  const at =
    stepsAt(run, names, (a) => ["running", "paused"].includes(a.status))[0] ??
    lastFailed(run, names);
  if (!at) return "Paused.";
  return `Paused at ${at.def.name}.` + because(at.attempt.error);
}

function failed(run: Run, events: Activity[], names: Names) {
  const end = events
    .filter(
      (e) =>
        !restricted(e) &&
        !e.callPath?.length &&
        !e.branchId &&
        ["rejected", "failed"].includes(e.kind),
    )
    .at(-1);
  if (end?.kind === "rejected") {
    const asked = events
      .filter(
        (e) =>
          e.kind === "approvalRequested" && e.seq < end.seq && !restricted(e),
      )
      .at(-1);
    const step = names.get(asked ? eventPlace(asked).step : end.stepId);
    return (
      (step ? `Stopped before ${step.name}.` : "Stopped.") +
      " Approval rejected" +
      (end.reason ? ": " + brief(end.reason) : ".")
    );
  }
  const at = lastFailed(run, names);
  if (!at) return "Failed.";
  return (
    `Stopped at ${at.def.name}.` +
    because(at.attempt.error ?? at.attempt.reason)
  );
}

// ---------------------------------------------------------------------------
// Passes

// Why the pass before this one was sent back, as recorded.
function sentBack(events: Activity[], names: Names, path: PassPath) {
  const { stepId: loop, iteration } = path.at(-1)!;
  const before = passEvents(events, [
    ...path.slice(0, -1),
    { stepId: loop, iteration: iteration - 1 },
  ]).filter((e) => !restricted(e) && !e.callPath?.length && !e.branchId);
  const route = before
    .filter((e) => e.kind === "routed" && e.to === loop)
    .at(-1);
  const step = route && names.get(route.stepId);
  if (!step) return "";
  // A recovery route records its category, such as `testFailure`.
  if (route.reason)
    return because(
      /^[a-z]+[A-Z]\w*$/.test(route.reason)
        ? spoken(route.reason)
        : route.reason,
    );
  const start = reviews(before.filter((e) => e.stepId === step.id)).at(-1);
  if (start && project(start, before).result?.verdict === "requestChanges")
    return " Changes requested.";
  return ` Sent back by ${step.name}.`;
}

function passOf(run: Run, events: Activity[], names: Names, view: RunView) {
  const steps = stepsAt(
    run,
    names,
    (a) => ["running", "paused"].includes(a.status) || retrying(a),
  );
  for (const { step, path } of steps) {
    // A pass waiting for approval has not started its Step yet.
    const inside: PassPath = step.iterations?.length
      ? [...path, { stepId: step.id, iteration: step.iterations.length }]
      : path;
    for (let depth = inside.length; depth; depth--) {
      const { stepId, iteration } = inside[depth - 1];
      const loop = view.loops[stepId];
      if (iteration < 2 || !loop) continue;
      return (
        `${names.get(stepId)!.name} · Pass ${iteration} of ${loop.limit}.` +
        sentBack(events, names, inside.slice(0, depth))
      );
    }
  }
}

// ---------------------------------------------------------------------------
// The Run

export type Drawn = Pick<Drawing, "definition" | "picture"> & {
  // The latest passes, as overlay() draws them.
  view: RunView;
};

const going = (run: Run) =>
  ["running", "paused", "waiting"].includes(run.status);

// `events` are the ones the reader may see, up to the moment shown.
export function describe(
  run: Run,
  events: Activity[],
  drawn?: Drawn,
): RunWords {
  const names = namesOf(drawn?.definition ?? runDefinition(run).definition);
  switch (run.status) {
    case "succeeded":
      return {
        activity:
          run.finishedAt != null
            ? `Finished in ${duration(run.finishedAt - run.startedAt)}.`
            : "Finished.",
      };
    case "failed":
      return { activity: failed(run, events, names) };
    case "cancelled": {
      const at = stepsAt(run, names, (a) => a.status === "cancelled").at(-1);
      return { activity: at ? `Cancelled at ${at.def.name}.` : "Cancelled." };
    }
    case "running":
    case "paused":
      return {
        activity:
          run.status === "paused"
            ? paused(run, events, names)
            : drawn
              ? running(run, names, drawn)
              : "Running.",
        pass: drawn && passOf(run, events, names, drawn.view),
      };
    default:
      return { activity: "Waiting to start." };
  }
}

// ---------------------------------------------------------------------------
// The dashboard: a Run and the events Watch sent for it

export interface Summary extends RunWords {
  progress?: string;
  drawing?: Drawing;
}

export function summarize(
  source: Run,
  stream: Activity[],
  kept?: Drawing,
): Summary {
  if (restricted(source)) return { activity: "Restricted" };
  const events = visibleActivity(source, stream);
  const run = {
    ...source,
    steps: source.steps.filter((s) => !restricted(s)),
    snapshot: hidden(source.snapshot) ? undefined : source.snapshot,
  };
  // A Run that ended shows no progress, so its picture is never drawn.
  if (!going(run)) return describe(run, events);
  const drawing = draw(run, kept);
  const { picture, definition, synthetic } = drawing;
  const view = overlay(picture, definition, run, events, {}, synthetic);
  return {
    ...describe(run, events, { ...drawing, view }),
    progress: progress(run, drawing, view),
    drawing,
  };
}

// ---------------------------------------------------------------------------
// Projects and times

// The shortest end of each path that no other project shares.
export function projectLabels(paths: string[]) {
  const parts = (path: string) => path.split("/").filter(Boolean);
  const end = (path: string, n: number) => parts(path).slice(-n).join("/");
  const all = [...new Set(paths)];
  return new Map(
    all.map((path) => {
      let n = 1;
      const shared = () =>
        all.some((other) => other !== path && end(other, n) === end(path, n));
      while (n < parts(path).length && shared()) n++;
      return [path, shared() ? path : end(path, n) || path];
    }),
  );
}

// How long ago, or undefined once the date tells more.
export function ago(at: number, now: number) {
  const minutes = Math.floor(Math.max(0, now - at) / 60_000);
  if (minutes < 1) return "just now";
  if (minutes < 60) return minutes + " min ago";
  const hours = Math.floor(minutes / 60);
  return hours < 24 ? hours + " h ago" : undefined;
}
