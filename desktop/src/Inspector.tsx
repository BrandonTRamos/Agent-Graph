import { openActionsRun } from "./service";
import {
  Findings,
  ReviewedChanges,
  ReviewerDetails,
  ReviewRound,
  ReviewRule,
  RoundPicker,
  type ReviewerRow,
} from "./ReviewRound";
import { judged, progress as reviewProgress, project, reviews } from "./review";
import { SessionControls } from "./Session";
import { Columns2, X } from "lucide-react";
import { sessions, Reviews } from "./Reviews";
import { Tabs, tabPanel } from "./Tabs";
import { Iterations, Passes } from "./Iterations";
import { ParallelBranches } from "./ParallelBranches";
import React, {
  useState,
  useEffect,
  useEffectEvent,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
} from "react";
import { Time, Recovery, Status, reason } from "./presentation";
import { hidden, redact, restricted } from "./evidence";
import type { Run, Activity, Step, Attempt } from "./service";
import { labels } from "./activity";
import { HumanData as Field, humanize, RawData } from "./HumanData";
import { allSteps, type Step as StepDef } from "./editor/definition";
import { WorkflowPicture } from "./canvas/WorkflowPicture";
import {
  present,
  routesOf,
  subtitleOf,
  type Card,
} from "./canvas/presentation";
import {
  eventPlace,
  latest,
  locate,
  overlay,
  passEvents,
  runDefinition,
  shownPasses,
  sourcesOf,
  statusOf,
  waitingFor,
  type LoopRun,
  type Passes as Chosen,
  type Place,
} from "./canvas/runState";
import { describe, progress, whatNext, type Next } from "./words";

type InspectorProps = {
  run: Run;
  events: Activity[];
  destination?: { step?: string; event?: Activity };
  onSelection: (id: string) => void;
  cursor?: Activity;
};

export default function Inspector(props: InspectorProps) {
  if (restricted(props.run)) return <p className="empty">Restricted</p>;
  const run = props.run;
  return (
    <Scope
      key={run.id}
      {...props}
      run={{
        ...run,
        steps: run.steps.filter((s) => !restricted(s)),
        snapshot: hidden(run.snapshot) ? undefined : run.snapshot,
      }}
    />
  );
}

export function pauseReason(root: Run) {
  if (root.authorization?.pending) return "Waiting for human approval.";
  if (root.loopPause) return "Loop limit reached.";
}

// Why a Step has not run, from the routes into it in its own pass.
function skipReason(
  scope: Run,
  step: Step,
  events: Activity[],
  root: Run,
  siblings: StepDef[],
  wait = "Waiting to start",
) {
  if (step.attempts.length) return "Restricted";
  const upstream = siblings.filter(
    (source) =>
      scope.steps.some((s) => s.id === source.id && !restricted(s)) &&
      routesOf(source).some((hop) => hop.to === step.id),
  );
  const route = events
    .filter(
      (e) =>
        e.kind === "routed" &&
        !e.callPath?.length &&
        !e.branchId &&
        !restricted(e) &&
        upstream.some((source) => source.id === e.stepId),
    )
    .at(-1);
  if (route && route.to !== step.id)
    return redact(
      `${route.stepId} selected ${route.to ?? "End"} instead of ${step.id}.`,
    );
  if (scope.status === "cancelled")
    return "Run cancelled before this Step started.";
  if (root.status === "paused")
    return (
      pauseReason(root) ?? "Paused. Resume to allow the next Step to start."
    );
  if (scope.status === "failed") return "Run failed before this Step started.";
  if (scope.status === "succeeded")
    return "Skipped. No active path reached this Step.";
  if (root.seconds && step.id === "report")
    return "Waiting for the timer to finish.";
  return wait;
}

// The card an event belongs to: a reviewer, a Parallel path or a Step. A
// Loop's own events select its tag.
function cardFor(
  e: Activity,
  cards: Map<string, Card>,
  loops: Set<string>,
): { key: string; passes: Chosen } {
  const { step, passes } = eventPlace(e);
  const reviewer = step + ":reviewer:" + e.reviewerIndex;
  const branch = e.branchStepId
    ? [
        step + ":" + e.branchId + ":" + e.branchStepId,
        step + ":item:" + e.branchStepId,
      ]
    : [];
  const key =
    (e.reviewerIndex != null && cards.has(reviewer) && reviewer) ||
    branch.find((id) => cards.has(id)) ||
    (cards.has(step) || loops.has(step) ? step : e.stepId);
  // A Loop's own event about a pass shows that pass.
  if (loops.has(key) && e.iteration != null)
    return { key, passes: { ...passes, [key]: e.iteration } };
  return { key, passes };
}

function Scope({
  run: root,
  events,
  destination,
  cursor,
  onSelection,
}: InspectorProps) {
  // The picture depends only on the definition, so a new Watch frame or a
  // Replay step redraws state, never the layout.
  const shape = JSON.stringify(
    root.snapshot?.definition ?? root.steps.map((s) => [s.id, s.name, s.next]),
  );
  const { definition, synthetic, picture, cards, defs, order } = useMemo(() => {
    const { definition, synthetic } = runDefinition(root);
    const picture = present(definition);
    return {
      definition,
      synthetic,
      picture,
      cards: new Map(picture.cards.map((c) => [c.id, c])),
      defs: new Map(allSteps(definition.steps).map((s) => [s.id, s])),
      // Reading order, for Alt+↑ and Alt+↓.
      order: picture.cards.filter((c) => c.role !== "start"),
    };
    // The Run Snapshot is frozen for this keyed Run. Rebuilding on each
    // Watch frame would invalidate all memoized cards and repeat layout.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [shape]);
  const loops = useMemo(
    () => new Set(picture.tags.map((t) => t.loop)),
    [picture],
  );
  const focus = cursor ?? destination?.event;
  const initialFocus = focus && cardFor(focus, cards, loops);
  // The passes a reader chose while watching Live. Replay never changes
  // them: it derives its own from the event it stands on at every seek,
  // and a pass picked in Replay lasts only until the next seek.
  const [livePasses, choosePasses] = useState<Chosen>(() =>
    !cursor && destination?.event ? (initialFocus?.passes ?? {}) : {},
  );
  const [picked, pick] = useState<{ seq: number; passes: Chosen }>();
  const passes = useMemo(
    () => shownPasses(livePasses, cursor, picked),
    [livePasses, cursor, picked],
  );
  const view = useMemo(
    () => overlay(picture, definition, root, events, passes, synthetic),
    [picture, definition, root, events, passes, synthetic],
  );
  // The Run's own words read its latest passes, whichever pass is on screen.
  const latestView = useMemo(
    () =>
      Object.keys(passes).length
        ? overlay(picture, definition, root, events, {}, synthetic)
        : view,
    [picture, definition, root, events, passes, synthetic, view],
  );
  const words = useMemo(
    () => describe(root, events, { definition, picture, view: latestView }),
    [root, events, definition, picture, latestView],
  );
  const firstCard = () => {
    const pending = root.authorization?.pending?.stepId;
    if (pending && (cards.has(pending) || loops.has(pending))) return pending;
    for (const status of ["failed", "paused", "running"])
      for (const card of order)
        if (view.cards[card.id]?.status === status) return card.id;
    return order[0]?.id ?? "";
  };
  const [selected, choose] = useState<string>(
    () =>
      initialFocus?.key ??
      (destination?.step &&
      (cards.has(destination.step) || loops.has(destination.step))
        ? destination.step
        : firstCard()),
  );
  const lanes = sessions(events);
  const [combined, compare] = useState(
    !focus && !destination?.step && lanes.length > 1,
  );
  const select = React.useCallback((id: string) => {
    compare(false);
    choose(id);
  }, []);
  // Replay and notifications move the selection to their event.
  const [last, remember] = useState({ destination, seq: cursor?.seq });
  if (last.destination !== destination || last.seq !== cursor?.seq) {
    remember({ destination, seq: cursor?.seq });
    const target = focus && cardFor(focus, cards, loops);
    if (target && (cursor || last.destination !== destination)) {
      select(target.key);
      // A notification opens Live on its pass; Replay derives its own.
      if (!cursor) choosePasses((chosen) => ({ ...chosen, ...target.passes }));
    } else if (destination?.step && last.destination !== destination)
      select(destination.step);
  }
  const stepOf = (key: string) => cards.get(key)?.step ?? key;
  const notify = useEffectEvent((id: string) => onSelection(stepOf(id)));
  useEffect(() => notify(selected), [selected]);

  const move = useEffectEvent((event: KeyboardEvent) => {
    if (
      !event.altKey ||
      !["ArrowUp", "ArrowDown"].includes(event.key) ||
      document.querySelector("dialog[open]")
    )
      return;
    event.preventDefault();
    const index = order.findIndex((c) => c.id === selected);
    const target =
      order[index + (event.key === "ArrowUp" ? -1 : 1)] ??
      (index < 0 ? order[0] : undefined);
    if (target) select(target.id);
  });
  useEffect(() => {
    window.addEventListener("keydown", move);
    return () => window.removeEventListener("keydown", move);
  }, []);

  const splitKey = "inspector-split-" + root.id;
  const [pinned, pin] = useState(() => localStorage.getItem(splitKey));
  function split(id: string | null) {
    pin(id);
    if (id) {
      localStorage.setItem(splitKey, id);
      const companion = lanes.find((l) => l.start.stepId !== stepOf(id));
      if (companion) select(companion.start.stepId);
    } else localStorage.removeItem(splitKey);
  }
  // The graph column's share, once the reader has resized it; until then
  // the stylesheet splits the view as the mockup does.
  const [width, setWidth] = useState(
    () => Number(localStorage.getItem("run-graph-width")) || undefined,
  );
  const splitRef = React.useRef<HTMLDivElement>(null);
  // The share on screen, which the divider reports and resizes from. The
  // stylesheet also keeps a chosen width within what the window can hold.
  const [share, measure] = useState<number>();
  function measured() {
    const { firstElementChild, clientWidth } = splitRef.current!;
    const graph = (firstElementChild as HTMLElement).offsetWidth;
    const percent = clientWidth ? Math.round((100 * graph) / clientWidth) : 44;
    return Math.min(65, Math.max(30, percent));
  }
  useLayoutEffect(() => {
    const update = () => measure(measured());
    update();
    const observer = new ResizeObserver(update);
    observer.observe(splitRef.current!);
    observer.observe(splitRef.current!.firstElementChild!);
    return () => observer.disconnect();
  }, []);
  function resize(change: (current: number) => number) {
    const next = Math.min(65, Math.max(30, change(measured())));
    localStorage.setItem("run-graph-width", String(next));
    setWidth(next);
  }
  const replay = !!cursor;
  const selectCard = React.useCallback(
    (card: Card) => select(card.id),
    [select],
  );

  // What the inspector shows for a card or a Loop tag.
  function target(key: string) {
    const card = cards.get(key);
    const loop = !card && loops.has(key) ? key : undefined;
    const id = card?.step ?? key;
    const holder = picture.cards.find((c) => c.loops.includes(id));
    const enclosing =
      card?.loops ??
      (holder ? holder.loops.slice(0, holder.loops.indexOf(id)) : []);
    const place = locate(root, enclosing, id, passes);
    const def = defs.get(id);
    const siblings =
      enclosing.length && defs.get(enclosing.at(-1)!)?.loop?.steps
        ? defs.get(enclosing.at(-1)!)!.loop!.steps
        : definition.steps;
    const wait = waitingFor(
      root,
      sourcesOf(definition.steps),
      enclosing,
      id,
      (loops, id) => locate(root, loops, id, passes),
    );
    return { key, card, loop, id, place, def, siblings, wait };
  }
  const main = target(selected);
  const secondary = pinned && pinned !== selected ? target(pinned) : undefined;
  if (!main.card && !main.loop && order[0] && selected !== order[0].id)
    select(order[0].id);
  const panel = (t: ReturnType<typeof target>, extra: Partial<PanelProps>) => (
    <Panel
      key={JSON.stringify([t.key, t.place.path, cursor?.seq])}
      root={root}
      replay={replay}
      scope={t.place.scope}
      place={t.place}
      step={
        t.place.step ?? {
          id: t.id,
          host: root.coordinator,
          attempts: [],
        }
      }
      def={t.def}
      siblings={t.siblings}
      wait={t.wait}
      title={t.card?.title ?? t.def?.name ?? humanize(t.id)}
      facts={
        synthetic
          ? undefined
          : t.def?.loop
            ? "Loop · up to " + (t.def.loop.maxIterations ?? 5) + " passes"
            : t.def && subtitleOf(t.def)
      }
      events={passEvents(events, t.place.path)}
      reviewer={t.card?.role === "reviewer" ? t.card.reviewer : undefined}
      onReviewer={
        t.def?.review && Array.isArray(t.def.review.reviewers)
          ? (i) => select(i === undefined ? t.id : t.id + ":reviewer:" + i)
          : undefined
      }
      branch={t.card?.branch}
      loop={t.loop ? view.loops[t.loop] : undefined}
      next={(attempt) =>
        whatNext(root, events, { definition, synthetic }, t.id, passes, attempt)
      }
      status={view.cards[t.key]?.status}
      choosePass={(pass) => {
        // No pass follows the latest.
        const change = (chosen: Chosen) => {
          const next = { ...chosen };
          if (pass === undefined) delete next[t.id];
          else next[t.id] = pass;
          return next;
        };
        if (cursor)
          pick((before) => ({
            seq: cursor.seq,
            passes: change(before?.seq === cursor.seq ? before.passes : {}),
          }));
        else choosePasses(change);
      }}
      focus={anchor(t.place.path, t.id)}
      {...extra}
    />
  );
  // The event Replay or a notification opened, addressed to the Step in
  // its pass.
  const anchor = (path: Place["path"], id: string) => {
    const event = cursor ?? destination?.event;
    const scoped = event && passEvents([event], path)[0];
    return scoped?.stepId === id ? scoped : undefined;
  };
  const pausedFor = pauseReason(root);
  return (
    <>
      {/* The decision panel above already says what the Run waits for. */}
      {!root.authorization?.pending && !root.loopPause && (
        <p className="run-activity">
          {words.activity} {words.pass && <small>{words.pass}</small>}
        </p>
      )}
      {root.decisions
        ?.filter((d) => !restricted(d) && d.stepId === main.id)
        .map((d) => (
          <p key={redact(d.title)} className="notice">
            {redact(d.title)}
          </p>
        ))}
      {!replay &&
        root.status === "paused" &&
        !pausedFor &&
        (root.snapshot || !!root.seconds) && (
          <p className="notice">
            {events.at(-1)?.kind === "deploymentUnknown" ? (
              "Deployment outcome unknown. Resume to check status only."
            ) : (
              <>
                {root.steps.some((s) =>
                  s.parallel
                    ? !restricted(s.parallel) &&
                      s.parallel.branches.some(
                        (b) => !restricted(b) && b.status === "running",
                      )
                    : latest(s)?.status === "running",
                ) && "Wait still running. "}
                Check the current Step before resuming.
              </>
            )}
          </p>
        )}
      {root.remainingEffects && (
        <p className="notice">
          {redact(root.remainingEffects.join(", ")) || "No remaining effects"}
        </p>
      )}
      <div
        ref={splitRef}
        className={width ? "split sized" : "split"}
        style={width ? ({ "--graph": width + "%" } as React.CSSProperties) : {}}
      >
        <div className="canvas run-canvas">
          <div className="row execution-heading">
            <h3 className="copy" title="Alt + ↑ or ↓ to switch Steps">
              Execution
            </h3>
            <small>
              {progress(root, { definition, synthetic }, latestView)}
            </small>
          </div>
          <WorkflowPicture
            picture={picture}
            run={view}
            selected={selected}
            viewKey={"run-viewport-" + root.id}
            onSelectCard={selectCard}
            onSelectTag={select}
          />
        </div>
        <div
          role="separator"
          tabIndex={0}
          className="divider"
          aria-label="Execution panel width"
          aria-orientation="vertical"
          aria-valuenow={share}
          aria-valuemin={30}
          aria-valuemax={65}
          title="Drag or use ← and → to resize"
          onPointerDown={(event) =>
            event.currentTarget.setPointerCapture(event.pointerId)
          }
          onPointerMove={(event) => {
            if (!event.currentTarget.hasPointerCapture(event.pointerId)) return;
            const bounds =
              event.currentTarget.parentElement!.getBoundingClientRect();
            resize(() =>
              Math.round((100 * (event.clientX - bounds.x)) / bounds.width),
            );
          }}
          onKeyDown={(event) => {
            if (event.key === "ArrowRight") resize((w) => w + 2);
            if (event.key === "ArrowLeft") resize((w) => w - 2);
          }}
        />
        <div className="inspectors">
          {combined && lanes.length > 1 ? (
            <Reviews lanes={lanes} select={select} />
          ) : (
            panel(main, {
              split: !secondary ? () => split(main.key) : undefined,
              compare:
                lanes.length > 1 &&
                lanes.some((l) => l.start.stepId === main.id)
                  ? () => compare(true)
                  : undefined,
            })
          )}
          {secondary && panel(secondary, { close: () => split(null) })}
        </div>
      </div>
    </>
  );
}

const attemptId = (a: Attempt) => [a.iteration ?? 1, a.number].join("/");
function ActionsLink({ data }: { data: unknown }) {
  const [status, setStatus] = useState("");
  if (
    !data ||
    typeof data !== "object" ||
    restricted(data as import("./evidence").Visibility) ||
    !("url" in data) ||
    typeof data.url !== "string"
  )
    return null;
  const match =
    /^https:\/\/github\.com\/([\w-]+)\/([\w.-]+)\/actions\/runs\/(\d+)$/.exec(
      data.url,
    );
  if (!match) return null;
  const [, owner, repository, id] = match;
  return (
    <>
      <button
        onClick={() => {
          openActionsRun(owner, repository, id)
            .then(() => setStatus("Opened Actions run"))
            .catch(() =>
              setStatus("Could not open browser. Copy the Actions URL below."),
            );
        }}
      >
        Open Actions run
      </button>
      {status && <small role="status">{status}</small>}
    </>
  );
}

function eventPath(e: Activity, path: string) {
  return [
    path,
    e.branchId && redact(e.branchId),
    e.branchStepId && redact(e.branchStepId),
    ...(e.callPath ?? []).map(
      (call) =>
        `Pass ${call.iteration} › ${humanize(call.stepId)} · Attempt ${call.attempt}`,
    ),
  ]
    .filter(Boolean)
    .join(" › ");
}

// Live entries arrive in bursts, so none of them is a live region.
const Event = React.memo(function Event({
  event: e,
  path,
}: {
  event: Activity;
  path: string;
}) {
  if (restricted(e)) return <article>Restricted</article>;
  const data = hidden(e.data)
    ? undefined
    : (e.data as { text?: unknown; prompt?: unknown } | undefined);
  const text =
    e.kind === "agentMessage" && typeof data?.text === "string"
      ? data.text
      : undefined;
  // The heading already says it, or a reviewer's Details show its prompt.
  const told = !!text || (e.kind === "reviewerStarted" && !!data?.prompt);
  return (
    <article data-seq={e.seq}>
      <Time at={e.at} />{" "}
      <span className="event-text">
        {redact(text || (e.message ?? labels[e.kind] ?? e.kind))}
      </span>
      {(!!e.callPath?.length || e.branchId) && (
        <p className="event-path">{eventPath(e, path)}</p>
      )}
      {e.kind === "loopEvaluated" && (
        <p>
          Pass {e.iteration} · {redact(e.reason ?? "")}
          {e.remaining != null && ` · ${e.remaining} remaining`}
        </p>
      )}
      {e.scope && <small> · Attempt {e.attempt}</small>}
      {e.actor && (
        <p>
          {redact(e.actor)}
          {e.scope && " · " + redact(e.scope)}
          {e.remember && " · Remembered"}
          {e.reason && " · " + redact(e.reason)}
        </p>
      )}
      {e.branchId && (e.branchAttempt != null || e.milestone) && (
        <p>
          {[
            e.branchAttempt != null && "Branch attempt " + e.branchAttempt,
            e.milestone && redact(e.milestone),
          ]
            .filter(Boolean)
            .join(" · ")}
        </p>
      )}
      {told ? (
        <p>
          <RawData value={e.data} />
        </p>
      ) : (
        e.data !== undefined && <Field value={e.data} />
      )}
      {e.error && <p className="error">{redact(e.error)}</p>}
      {e.callPath && <Recovery value={e.recovery} />}
      {e.timedOut && (
        <p className="error">
          Command timed out. Inspect the Workspace before retrying.
        </p>
      )}
      {e.github !== undefined && (
        <>
          <ActionsLink data={e.github} />
          <Field label="GitHub" value={e.github} />
        </>
      )}
      {e.operation !== undefined && (
        <Field label="Deployment operation" value={e.operation} />
      )}
      {e.kind === "deploymentUnknown" && <p>{redact(e.reason ?? "")}</p>}
      {e.tool && <p>{redact(e.tool)}</p>}
      {e.arguments !== undefined && (
        <Field label="Arguments" value={e.arguments} />
      )}
      {e.result !== undefined && <Field label="Result" value={e.result} />}
      {e.stdout !== undefined && <Field label="stdout" value={e.stdout} />}
      {e.stderr !== undefined && <Field label="stderr" value={e.stderr} />}
      {e.exitCode != null && <small>Exit code {e.exitCode}</small>}
      {e.kind === "routed" && (
        <>
          {e.reason && <p>{redact(e.reason)}</p>}
          {e.conditions !== undefined && (
            <Field label="Conditions" value={e.conditions} />
          )}
          <p>→ {redact(e.to ?? "End")}</p>
        </>
      )}
    </article>
  );
});

function WhatNext({ next }: { next?: Next }) {
  if (!next) return null;
  return (
    <div className="next">
      <h3>What happens next</h3>
      {next.taken && <p>{next.taken}</p>}
      {next.reason && <p>{next.reason}</p>}
      {next.outcomes && (
        <dl>
          {next.outcomes.map(({ when, then }, i) => (
            <div key={i}>
              {when && <dt>{when}</dt>}
              <dd>{then}</dd>
            </div>
          ))}
        </dl>
      )}
    </div>
  );
}

const tabs = ["Activity", "Data", "Changes", "Details"];
const reviewerTabs = ["Activity", "Findings", "Changes", "Details"];

// A Review Round inside a Parallel path keeps its own events apart from
// another path's: a round matches by Step, Attempt and call path only.
const reviewBranch = (event: Activity) =>
  event.branchId ? JSON.stringify([event.branchId, event.branchStepId]) : "";

// A reviewer as configured, before its first round starts.
function plannedReviewer(
  def?: StepDef,
  index?: number,
): ReviewerRow | undefined {
  const reviewers = def?.review?.reviewers;
  if (index === undefined || !Array.isArray(reviewers)) return;
  return { ...reviewers[index], timeline: [] };
}

interface PanelProps {
  root: Run;
  // The Run or Loop pass that holds the Step.
  scope: Run;
  place: Place;
  step: Step;
  def?: StepDef;
  siblings: StepDef[];
  // What the Step waits for before it can start.
  wait?: string;
  title: string;
  facts?: string;
  events: Activity[];
  // A reviewer card shows that reviewer's session and evidence.
  reviewer?: number;
  onReviewer?: (index?: number) => void;
  // A Parallel path card opens its branch.
  branch?: string;
  // A Loop tag shows the passes and picks the one the cards draw.
  loop?: LoopRun;
  // The selected card's own state, as the picture draws it.
  status?: string;
  // Where the Run goes after the Step's Attempt.
  next: (attempt?: Attempt) => Next | undefined;
  choosePass: (pass?: number) => void;
  focus?: Activity;
  replay: boolean;
  split?: () => void;
  close?: () => void;
  compare?: () => void;
}

function Panel({
  root,
  scope,
  step,
  def,
  siblings,
  wait,
  title,
  facts,
  events,
  reviewer,
  onReviewer,
  branch: path,
  loop,
  status,
  next,
  choosePass,
  focus,
  replay,
  compare,
  split,
  close,
}: PanelProps) {
  const [chosenTab, show] = useState<string>();
  const [selected, choose] = useState<string | undefined>(
    focus?.stepId === step.id
      ? [
          focus.callPath?.length || focus.branchId || step.iterations
            ? 1
            : (focus.iteration ?? 1),
          focus.attempt,
        ].join("/")
      : undefined,
  );
  const [following, follow] = useState(!focus);
  const focusSeq = focus?.seq;
  useLayoutEffect(() => {
    if (focusSeq != null)
      timeline.current
        ?.querySelector('[data-seq="' + focusSeq + '"]')
        ?.scrollIntoView({ block: "nearest" });
  }, [focusSeq]);
  // An inline Loop's passes belong to its body cards. Its own events are
  // the ones between passes.
  const inline = !!def?.loop?.steps;
  const attempts = step.attempts.filter((a) => !restricted(a));
  const attempt =
    attempts.find((a) => attemptId(a) === selected) ?? attempts.at(-1);
  const stream = events.filter(
    (e) =>
      e.stepId === step.id &&
      !(inline && e.callPath?.length) &&
      (e.attempt === (attempt?.number ?? 1) ||
        (!selected &&
          e.attempt > step.attempts.length &&
          ["approvalRequested", "rejected", "approved"].includes(e.kind))) &&
      (step.iterations ||
        e.callPath?.length ||
        e.branchId ||
        (e.iteration ?? 1) === (attempt?.iteration ?? 1)),
  );
  const allStarts = reviews(stream);
  const lastReview = allStarts.at(-1);
  const hasReviews = !!lastReview;
  const branches = new Map(allStarts.map((e) => [reviewBranch(e), e]));
  const [chosenBranch, chooseBranch] = useState(focus && reviewBranch(focus));
  const branch =
    chosenBranch !== undefined && branches.has(chosenBranch)
      ? chosenBranch
      : lastReview && reviewBranch(lastReview);
  const reviewFocus =
    !focus ||
    allStarts.some(
      (start) =>
        reviewBranch(start) === reviewBranch(focus) &&
        JSON.stringify(start.callPath) === JSON.stringify(focus.callPath),
    );
  const reviewStream = stream.filter((e) => reviewBranch(e) === branch);
  const starts = reviews(reviewStream);
  const [chosenRound, chooseRound] = useState<number>();
  const start = starts.find((e) => e.seq === chosenRound) ?? starts.at(-1);
  const projection = start && project(start, reviewStream);
  const roundNumber = start ? starts.indexOf(start) + 1 : 0;
  // A Review without reviewer cards keeps the chosen reviewer here.
  const [named, nameReviewer] = useState<number>();
  const chosenReviewer = onReviewer ? reviewer : named;
  // Its tabs take the place of the Step's.
  const row: ReviewerRow | undefined = projection
    ? projection.rows.find((r) => r.index === chosenReviewer)
    : stream.some((e) => e.kind === "reviewStarted")
      ? undefined // Restricted
      : plannedReviewer(def, reviewer);
  // No verdict can follow, whether or not the round recorded its end.
  const over =
    projection?.finished ||
    attempt?.finishedAt != null ||
    status === "skipped" ||
    status === "cancelled";
  const inspectReviewer = (index?: number) => {
    show(undefined);
    (onReviewer ?? nameReviewer)(index);
  };
  const batch = step.parallel && !restricted(step.parallel) && step.parallel;
  const legacy = !inline && !def?.parallel && !!step.iterations;
  const preferred = row
    ? "Activity"
    : hasReviews && (reviewFocus || reviewer !== undefined)
      ? "Reviews"
      : batch
        ? "Branches"
        : "Activity";
  const panelTabs = row
    ? reviewerTabs
    : [
        ...(hasReviews ? ["Reviews"] : []),
        ...(batch ? ["Branches"] : []),
        ...tabs,
        ...(legacy ? ["Iterations"] : []),
      ];
  const tab =
    chosenTab === undefined
      ? preferred
      : panelTabs.includes(chosenTab)
        ? chosenTab
        : "Activity";
  const stepTab = !row && !["Activity", "Reviews", "Branches"].includes(tab);
  const summary = (def?.metadata as { summary?: unknown } | undefined)?.summary;
  const description = typeof summary === "string" ? summary : undefined;
  const changes = stream.filter(
    (e) =>
      !restricted(e) &&
      (e.kind === "agentChanges" ||
        (e.kind === "workspaceChanges" && (e.callPath?.length || e.branchId))),
  );
  const entries = row ? row.timeline : stream;
  const session = row ? row.session : attempt?.session;
  const live =
    !replay &&
    attempt?.status === "running" &&
    (!row ||
      (attempt === attempts.at(-1) &&
        start === starts.at(-1) &&
        !row.report &&
        !row.error &&
        !!row.session?.actions.length &&
        ["running", "paused"].includes(root.status)));
  const heading = !row
    ? title
    : reviewer === undefined
      ? redact(row.id) + " review"
      : title;
  const timeline = useRef<HTMLDivElement>(null);
  const tabsId = useId();
  const id = attempt && attemptId(attempt);
  useLayoutEffect(() => {
    if (tab === "Activity" && following && timeline.current)
      timeline.current.scrollTop = timeline.current.scrollHeight;
  }, [id, following, entries.length, tab]);
  const planned = def?.review?.reviewers;
  const judge = projection
    ? judged(projection.round)
    : Array.isArray(planned) && planned.length === 3;
  const back = judge ? "All reviews" : "Both reviews";
  const pickers = (
    <>
      {branches.size > 1 && (
        <label>
          Review branch
          <select
            value={branch}
            onChange={(e) => {
              chooseBranch(e.target.value);
              inspectReviewer(undefined);
            }}
          >
            {Array.from(branches, ([key, e]) => (
              <option key={key} value={key}>
                {redact(
                  [e.branchId, e.branchStepId].filter(Boolean).join(" › "),
                ) || title}
              </option>
            ))}
          </select>
        </label>
      )}
      {start && (
        <RoundPicker starts={starts} start={start} choose={chooseRound} />
      )}
    </>
  );
  const loopEvents = inline
    ? stream.filter((e) => e.kind === "loopEvaluated")
    : [];
  return (
    <aside>
      <div className="identity">
        {compare && (
          <button className="both" onClick={compare}>
            Both reviews
          </button>
        )}
        {row && (
          <button
            className="back"
            aria-label={back}
            onClick={() => inspectReviewer(undefined)}
          >
            ← {back}
          </button>
        )}
        <div className="row">
          <h1 className="copy">{heading}</h1>
          {row && (row.report || reviewer === undefined) ? (
            <span className={"count " + (row.report?.verdict ?? "")}>
              {reviewProgress(row, over)}
            </span>
          ) : (
            <Status
              value={
                loop?.paused
                  ? "paused"
                  : (status ?? attempt?.status ?? statusOf(scope, step))
              }
            />
          )}
          {split && (
            <button
              title="Pin this Step and inspect another"
              aria-label="Split inspector"
              onClick={split}
            >
              <Columns2 />
            </button>
          )}
          {close && (
            <button
              title="Close split"
              aria-label="Close split"
              onClick={close}
            >
              <X />
            </button>
          )}
        </div>
        {row ? (
          <>
            {row.area && <p>{redact(row.area)}</p>}
            {pickers}
          </>
        ) : (
          <>
            <div className="row">
              {facts && <span className="kind-badge">{facts}</span>}
              <code className="step-id">{redact(step.id)}</code>
              <small>Host · {redact(step.host)}</small>
            </div>
            {description && <p>{redact(description)}</p>}
          </>
        )}
        {loop && (
          <Passes
            loop={loop}
            events={loopEvents}
            choose={choosePass}
            replay={replay}
          />
        )}
        {!inline && (
          <div className="row">
            {attempts.map((a) => (
              <button
                key={attemptId(a)}
                className="btn"
                aria-pressed={a === attempt}
                onClick={() => choose(attemptId(a))}
              >
                {a.iteration && <>Iteration {a.iteration} · </>}Attempt{" "}
                {a.number}
              </button>
            ))}
          </div>
        )}
        {attempt && (
          <p>
            Started <Time at={attempt.startedAt} />{" "}
            {attempt.finishedAt ? (
              <>
                Ended <Time at={attempt.finishedAt} /> · Duration{" "}
                {(attempt.finishedAt - attempt.startedAt) / 1000} s
              </>
            ) : (
              !step.parallel &&
              !step.iterations &&
              !attempt.resources &&
              !attempt.external &&
              attempt.dueAt && (
                <>
                  Due <Time at={attempt.dueAt} />
                </>
              )
            )}
          </p>
        )}
        <Recovery value={attempt?.recovery} />
        {reason(attempt) ??
          (step.reason && redact(step.reason)) ??
          (!attempt && skipReason(scope, step, events, root, siblings, wait))}
      </div>
      <div className="tabs row">
        <Tabs
          id={tabsId}
          label={heading}
          names={panelTabs}
          selected={tab}
          select={show}
        />
        {tab === "Activity" && (
          <button
            className="follow"
            onClick={() => {
              if (following) choose(id);
              follow(!following);
            }}
          >
            {following ? "Stop following" : "Resume following"}
          </button>
        )}
      </div>
      <div
        key={id}
        hidden={tab !== "Activity"}
        className="content"
        ref={timeline}
        {...tabPanel(tabsId, "Activity")}
      >
        {entries.map((e) => (
          <Event key={e.seq} event={e} path={title} />
        ))}
        {live && session && !hidden(session) && (
          <SessionControls key={session.turn} id={root.id} session={session} />
        )}
        {!entries.length && (
          <p>
            {row?.report
              ? "Retained from an earlier Attempt."
              : row && !over
                ? "Waiting to start."
                : "No activity recorded"}
          </p>
        )}
        {!row && attempt?.output != null && (
          <Field label="Output" value={attempt.output} />
        )}
      </div>
      {row && tab !== "Activity" && (
        <div key={tab} className="content" {...tabPanel(tabsId, tab)}>
          {tab === "Findings" && <Findings row={row} finished={over} />}
          {tab === "Changes" && <ReviewedChanges round={projection?.round} />}
          {tab === "Details" && (
            <ReviewerDetails
              row={row}
              round={projection?.round}
              number={roundNumber}
              step={step}
              workspace={attempt?.workspace ?? root.workspace?.path}
            />
          )}
        </div>
      )}
      {row && projection && (
        <div className="next">
          <ReviewRule projection={projection} />
        </div>
      )}
      {tab === "Reviews" && projection && (
        <div className="content review-rounds" {...tabPanel(tabsId, tab)}>
          {pickers}
          <ReviewRound
            projection={projection}
            number={roundNumber}
            open={(index) => {
              chooseRound(projection.start.seq);
              inspectReviewer(index);
            }}
          />
        </div>
      )}
      {tab === "Branches" && batch && (
        <div className="branches" {...tabPanel(tabsId, tab)}>
          <ParallelBranches batch={batch} status={root.status} open={path} />
        </div>
      )}
      {stepTab && (
        <div key={tab} className="content" {...tabPanel(tabsId, tab)}>
          {tab === "Iterations" && (
            <Iterations
              step={step}
              def={def}
              events={events.filter(
                (e) => e.stepId === step.id && !restricted(e),
              )}
            />
          )}
          {tab === "Data" && (
            <>
              <Field
                label="Resolved inputs and sources"
                value={
                  attempt?.inputs ??
                  (hidden(attempt?.resources)
                    ? attempt?.resources
                    : attempt?.resources?.inputs)
                }
              />
              <Field
                label="Run inputs"
                value={root.inputs ?? root.snapshot?.inputs}
              />
              <Field label="Prompt" value={attempt?.prompt} />
              <Field
                label="Validated outputs"
                value={attempt?.outputs ?? attempt?.output ?? undefined}
              />
            </>
          )}
          {tab === "Changes" && (
            <>
              {changes.map((e) => (
                <Field
                  key={e.seq}
                  label={eventPath(e, "Workspace")}
                  value={
                    e.kind === "agentChanges"
                      ? e.data
                      : { diff: e.diff, artifacts: e.artifacts }
                  }
                />
              ))}
              {attempt?.diff == null &&
                attempt?.artifacts == null &&
                !changes.length && (
                  <p>
                    Unavailable · No Workspace changes recorded for this
                    Attempt.
                  </p>
                )}
              {attempt?.diff != null && (
                <Field label="Diff summary" value={attempt.diff} />
              )}
              {attempt?.artifacts != null && (
                <Field
                  label="Artifacts and working tree"
                  value={attempt.artifacts}
                />
              )}
            </>
          )}
          {tab === "Details" && (
            <>
              <Field label="Step ID" value={step.id} />
              <Field label="Host" value={step.host} />
              <Field
                label="Workspace"
                value={attempt?.workspace ?? root.workspace?.path}
              />
              <Field
                label="Branch"
                value={attempt?.branch ?? root.workspace?.branch}
              />
              <Field label="Execution profile" value={attempt?.profile} />
              {attempt?.resources && (
                <Field label="Allowed resources" value={attempt.resources} />
              )}
              {def?.command && <Field label="Command" value={def.command} />}
              {def?.typescript && (
                <>
                  <Field
                    label="Input mapping"
                    value={
                      hidden(def.typescript)
                        ? def.typescript
                        : def.typescript?.inputs
                    }
                  />
                  {/* The source frozen for this Run: inline, or a captured file. */}
                  {def.scriptFile ? (
                    <Field
                      label={def.scriptFile}
                      value={root.snapshot?.files?.[def.scriptFile]}
                    />
                  ) : (
                    <Field label="Script" value={def.script} />
                  )}
                </>
              )}
              {attempt?.deployment && (
                <Field label="Deployment" value={attempt.deployment} />
              )}
              {attempt?.session ? (
                <Field label="Agent Session" value={attempt.session} />
              ) : (
                <Field label="Model" value={attempt?.model} />
              )}
            </>
          )}
        </div>
      )}
      <WhatNext next={next(attempt)} />
    </aside>
  );
}
