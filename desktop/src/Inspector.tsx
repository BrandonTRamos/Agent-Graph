import { invoke } from "@tauri-apps/api/core";
import { ReviewRound, reviews } from "./ReviewRound";
import { SessionControls } from "./Session";
import { Columns2, X } from "lucide-react";
import { sessions, Reviews } from "./Reviews";
import { Iterations } from "./Iterations";
import React, { useState, useEffect, useLayoutEffect, useRef } from "react";
import {
  Time,
  Recovery,
  Status,
  workflowOf,
  stateOf,
  latest,
  reason,
} from "./presentation";
import { RunGraph, skipReason, pauseReason } from "./RunGraph";
import { redact, restricted } from "./evidence";
import type { Run, Activity, Step, Attempt } from "./service";

import { labels } from "./activity";
import { HumanData as Field } from "./HumanData";
import {
  definition,
  eventStack,
  hidden,
  humanize,
  latestPass,
  loopLimit,
  metadataSummary,
  providerName,
  resolveScope,
  reviewBranch,
  scopeEvents,
  stepKind,
  stepSummary,
  stepTitle,
  type Drill,
  type RichDefinition,
} from "./stepMeta";

type InspectorProps = {
  run: Run;
  events: Activity[];
  destination?: { step?: string; event?: Activity };
  onSelection: (id: string) => void;
  cursor?: Activity;
};
type OpenGraph = (stepId: string, iteration: number) => void;

export default function Inspector(props: InspectorProps) {
  if (restricted(props.run)) return <p className="empty">Restricted</p>;
  const run = props.run;
  return (
    <Navigator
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

function Navigator({
  run: root,
  events: history,
  destination,
  cursor,
  onSelection,
}: InspectorProps) {
  const focus = cursor ?? destination?.event;
  const [drillStack, navigate] = useState<Drill[]>(() =>
    focus ? eventStack(focus) : [],
  );
  const [lastTarget, remember] = useState({ destination, seq: cursor?.seq });
  const [returnTo, restore] = useState<string>();
  if (
    lastTarget.destination !== destination ||
    lastTarget.seq !== cursor?.seq
  ) {
    remember({ destination, seq: cursor?.seq });
    if (cursor || lastTarget.destination !== destination) {
      navigate(focus ? eventStack(focus) : []);
      restore(undefined);
    }
  }
  const { run, levels } = resolveScope(root, drillStack);
  const stack =
    levels.length === drillStack.length
      ? drillStack
      : drillStack.slice(0, levels.length);
  const events = scopeEvents(history, stack, run);
  const rootStepId = stack[0]?.stepId;
  const notify = useRef(onSelection);
  useLayoutEffect(() => {
    notify.current = onSelection;
  }, [onSelection]);
  const reportSelection = React.useCallback(
    (id: string) => notify.current(rootStepId ?? id),
    [rootStepId],
  );
  const activeFocus = focus && events.find((e) => e.seq === focus.seq);
  const rootName = redact(
    root.snapshot?.definition.name || root.title || workflowOf(root),
  );
  const trail = [
    rootName,
    ...levels.flatMap(({ step, def, iteration }) => [
      stepTitle(def, step),
      ...(def?.loop || (step.iterations?.length ?? 0) > 1
        ? ["Pass " + iteration]
        : []),
    ]),
  ].join(" › ");
  const open = React.useCallback(
    (stepId: string, iteration: number) => {
      restore(undefined);
      navigate([...stack, { stepId, iteration }]);
    },
    [stack],
  );
  function jump(depth: number) {
    restore(stack[depth]?.stepId);
    navigate(stack.slice(0, depth));
  }
  function pass(iteration: number) {
    restore(undefined);
    navigate([
      ...stack.slice(0, -1),
      { ...stack[stack.length - 1], iteration },
    ]);
  }
  return (
    <Scope
      key={JSON.stringify(stack)}
      {...{ root, run, events, levels, rootName, trail, jump, pass, open }}
      initial={
        returnTo ??
        activeFocus?.stepId ??
        (!levels.length ? destination?.step : undefined)
      }
      alert={cursor ? undefined : activeFocus}
      cursor={cursor && activeFocus}
      replay={!!cursor}
      onSelection={reportSelection}
    />
  );
}

function Scope({
  root,
  run,
  events,
  initial,
  alert,
  cursor,
  onSelection,
  levels,
  rootName,
  trail,
  jump,
  pass,
  open,
  replay,
}: Omit<InspectorProps, "destination"> & {
  root: Run;
  initial?: string;
  alert?: Activity;
  levels: ReturnType<typeof resolveScope>["levels"];
  rootName: string;
  trail: string;
  jump: (depth: number) => void;
  pass: (iteration: number) => void;
  open: OpenGraph;
  replay: boolean;
}) {
  const lanes = sessions(events);
  const splitKey =
    "inspector-split-" +
    run.id +
    levels.map((l) => "/" + l.stepId + "/" + l.iteration).join("");
  const [pinned, pin] = useState(() => localStorage.getItem(splitKey));
  const secondary = run.steps.find((s) => s.id === pinned);
  function split(id: string | null) {
    pin(id);
    if (id) {
      localStorage.setItem(splitKey, id);
      const companion = lanes.find((l) => l.start.stepId !== id);
      if (companion) select(companion.start.stepId);
    } else localStorage.removeItem(splitKey);
  }
  const [combined, compare] = useState(!initial && lanes.length > 1);
  const [selected, chooseStep] = useState(
    () =>
      initial ??
      run.authorization?.pending?.stepId ??
      run.steps.find((s) => latest(s)?.status === "failed")?.id ??
      run.steps.find((s) => ["running", "paused"].includes(stateOf(run, s)))
        ?.id ??
      run.steps.find((s) => stepKind(definition(run, s), s) !== "data")?.id ??
      run.steps[0]?.id,
  );
  const select = React.useCallback((id: string) => {
    compare(false);
    chooseStep(id);
  }, []);
  const [lastCursor, remember] = useState(cursor?.seq);
  if (cursor?.seq !== lastCursor) {
    remember(cursor?.seq);
    if (cursor) select(cursor.stepId);
  }
  const [target, setTarget] = useState(initial);
  if (target !== initial) {
    setTarget(initial);
    if (initial) select(initial);
  }
  const step = run.steps.find((s) => s.id === selected) ?? run.steps[0];
  if (step && step.id !== selected) select(step.id);
  useEffect(() => onSelection(selected), [selected, onSelection]);
  const [width, resize] = useState(
    () => Number(localStorage.getItem("execution-width")) || 44,
  );
  useEffect(() => {
    localStorage.setItem("execution-width", String(width));
  }, [width]);
  if (!step) return <p className="empty">Steps unavailable</p>;
  const pausedFor = pauseReason(root);
  return (
    <>
      {run.decisions
        ?.filter((d) => !restricted(d) && d.stepId === selected)
        .map((d) => (
          <p key={redact(d.title)} className="notice">
            {redact(d.title)}
          </p>
        ))}
      {!replay && levels.length > 0 && run.status === "paused" && pausedFor && (
        <p className="notice">{pausedFor}</p>
      )}
      {!replay &&
        run.status === "paused" &&
        !pausedFor &&
        (run.snapshot || !!run.seconds) && (
          <p className="notice">
            {events.at(-1)?.kind === "deploymentUnknown" ? (
              "Deployment outcome unknown. Resume to check status only."
            ) : (
              <>
                {run.steps.some((s) =>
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
      {run.remainingEffects && (
        <p className="notice">
          {redact(run.remainingEffects.join(", ")) || "No remaining effects"}
        </p>
      )}
      <div
        className="split"
        style={{
          gridTemplateColumns: `clamp(250px,${width}%,100% - 310px) 1px minmax(0,1fr)`,
        }}
      >
        <RunGraph
          root={root}
          run={run}
          events={events}
          selected={selected}
          select={select}
          focus={cursor ?? alert}
          {...{ levels, rootName, jump, pass }}
          onDrillIn={open}
        />
        <div
          role="separator"
          tabIndex={0}
          className="divider"
          aria-label="Execution panel width"
          aria-orientation="vertical"
          aria-valuenow={width}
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
            resize(
              Math.min(
                65,
                Math.max(
                  30,
                  Math.round((100 * (event.clientX - bounds.x)) / bounds.width),
                ),
              ),
            );
          }}
          onKeyDown={(event) => {
            if (event.key === "ArrowRight") resize(Math.min(65, width + 2));
            if (event.key === "ArrowLeft") resize(Math.max(30, width - 2));
          }}
        />
        <div className="inspectors">
          {combined && lanes.length > 1 ? (
            <Reviews lanes={lanes} select={select} />
          ) : (
            <Panel
              root={root}
              replay={replay}
              trail={trail}
              open={open}
              split={!secondary ? () => split(step.id) : undefined}
              compare={
                lanes.length > 1 &&
                lanes.some((l) => l.start.stepId === step.id)
                  ? () => compare(true)
                  : undefined
              }
              key={JSON.stringify([step.id, cursor?.seq, alert?.seq])}
              focus={cursor ?? (alert?.stepId === step.id ? alert : undefined)}
              run={run}
              step={step}
              events={events}
            />
          )}
          {secondary && (
            <Panel
              root={root}
              replay={replay}
              trail={trail}
              open={open}
              key={"pin-" + secondary.id}
              step={secondary}
              events={events}
              run={run}
              close={() => split(null)}
            />
          )}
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
          invoke("open_actions_run", { owner, repository, id })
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

const Event = React.memo(function Event({
  event: e,
  path,
}: {
  event: Activity;
  path: string;
}) {
  if (restricted(e)) return <article>Restricted</article>;
  return (
    <article data-seq={e.seq}>
      <Time at={e.at} /> {redact(e.message ?? labels[e.kind] ?? e.kind)}
      {(!!e.callPath?.length || e.branchId) && (
        <p className="event-path">{eventPath(e, path)}</p>
      )}
      {e.kind === "loopEvaluated" && (
        <p>
          Iteration {e.iteration} · {redact(e.reason ?? "")}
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
      {e.data !== undefined && <Field value={e.data} />}
      {e.error && <p role="alert">{redact(e.error)}</p>}
      {e.callPath && <Recovery value={e.recovery} />}
      {e.timedOut && (
        <p role="alert">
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

const tabs = ["Activity", "Data", "Changes", "Details"];

function identity(def: RichDefinition | undefined, step: Step) {
  const kind = stepKind(def, step);
  switch (kind) {
    case "agent": {
      const agent = def?.agent ?? latest(step)?.session;
      return !hidden(agent) && agent?.provider
        ? "Agent · " + providerName(agent.provider)
        : "Agent";
    }
    case "github":
      return stepSummary(def && { ...def, metadata: undefined }, step);
    case "loop":
      return `Loop · ${step.iterations?.length ?? 0} / ${loopLimit(def, step)} passes`;
    case "typescript":
      return "TypeScript";
    default:
      return humanize(kind);
  }
}

function Panel({
  root,
  trail,
  open,
  replay,
  compare,
  split,
  close,
  run,
  step,
  events,
  focus,
}: {
  root: Run;
  run: Run;
  step: Step;
  trail: string;
  open: OpenGraph;
  split?: () => void;
  close?: () => void;
  focus?: Activity;
  replay: boolean;
  compare?: () => void;
  events: Activity[];
}) {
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
  useLayoutEffect(() => {
    if (focus)
      timeline.current
        ?.querySelector('[data-seq="' + focus.seq + '"]')
        ?.scrollIntoView({ block: "nearest" });
  }, [focus?.seq]);
  const attempts = step.attempts.filter((a) => !restricted(a));
  const attempt =
    attempts.find((a) => attemptId(a) === selected) ?? attempts.at(-1);
  const stream = events.filter(
    (e) =>
      e.stepId === step.id &&
      (e.attempt === (attempt?.number ?? 1) ||
        (!selected &&
          e.attempt > step.attempts.length &&
          ["approvalRequested", "rejected", "approved"].includes(e.kind))) &&
      (step.iterations ||
        e.callPath?.length ||
        e.branchId ||
        (e.iteration ?? 1) === (attempt?.iteration ?? 1)),
  );
  const starts = reviews(stream);
  const lastReview = starts.at(-1);
  const hasReviews = !!lastReview;
  const branches = new Map(starts.map((e) => [reviewBranch(e), e]));
  const [chosenBranch, chooseBranch] = useState(focus && reviewBranch(focus));
  const branch =
    chosenBranch !== undefined && branches.has(chosenBranch)
      ? chosenBranch
      : lastReview && reviewBranch(lastReview);
  const reviewFocus =
    !focus ||
    starts.some(
      (start) =>
        reviewBranch(start) === reviewBranch(focus) &&
        JSON.stringify(start.callPath) === JSON.stringify(focus.callPath),
    );
  const tab =
    chosenTab === "Reviews" && !hasReviews
      ? "Activity"
      : (chosenTab ?? (hasReviews && reviewFocus ? "Reviews" : "Activity"));
  const script = definition(run, step);
  const hasIterations = !script?.parallel && !!step.iterations;
  const panelTabs = [
    ...(hasReviews ? ["Reviews"] : []),
    ...tabs,
    ...(hasIterations ? ["Iterations"] : []),
  ];
  const title = stepTitle(script, step);
  const pass = script?.parallel
    ? undefined
    : latestPass(step, run.snapshot?.children?.[step.id]);
  const kind = stepKind(script, step);
  const summary = metadataSummary(script);
  const changes = stream.filter(
    (e) =>
      !restricted(e) &&
      (e.kind === "agentChanges" ||
        (e.kind === "workspaceChanges" && (e.callPath?.length || e.branchId))),
  );
  const timeline = useRef<HTMLDivElement>(null);
  const id = attempt && attemptId(attempt);
  useLayoutEffect(() => {
    if (tab === "Activity" && following && timeline.current)
      timeline.current.scrollTop = timeline.current.scrollHeight;
  }, [id, following, stream.length, tab]);
  return (
    <aside>
      <div className="identity">
        {compare && (
          <button className="both" onClick={compare}>
            Both reviews
          </button>
        )}
        <div className="row">
          <h1 className="copy">{title}</h1>
          <Status value={attempt?.status ?? stateOf(run, step)} />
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
        <div className="row">
          <span className={"kind-badge kind-" + kind}>
            {identity(script, step)}
          </span>
          <code className="step-id">{redact(step.id)}</code>
          <small>Host · {redact(step.host)}</small>
        </div>
        {summary && <p>{summary}</p>}
        {pass && (
          <button className="open-inner" onClick={() => open(step.id, pass)}>
            Inspect inner steps →
          </button>
        )}
        <div className="row">
          {attempts.map((a) => (
            <button
              key={attemptId(a)}
              className="btn"
              aria-pressed={a === attempt}
              onClick={() => choose(attemptId(a))}
            >
              {a.iteration && <>Iteration {a.iteration} · </>}Attempt {a.number}
            </button>
          ))}
        </div>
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
          (!attempt && skipReason(run, step, events, root))}
      </div>
      <div className="tabs row">
        {panelTabs.map((name) => (
          <button
            aria-pressed={tab === name}
            key={name}
            onClick={() => show(name)}
          >
            {name}
          </button>
        ))}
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
        aria-label="Timeline"
        ref={timeline}
      >
        {stream.map((e) => (
          <Event key={e.seq} event={e} path={trail + " › " + title} />
        ))}
        {!replay &&
          attempt?.session &&
          !hidden(attempt.session) &&
          attempt.status === "running" && (
            <SessionControls
              key={attempt.session.turn}
              id={run.id}
              session={attempt.session}
            />
          )}
        {!stream.length && <p>No activity recorded</p>}
        {attempt?.output != null && (
          <Field label="Output" value={attempt.output} />
        )}
      </div>
      {tab === "Reviews" && (
        <>
          {branches.size > 1 && (
            <label>
              Review branch
              <select
                value={branch}
                onChange={(e) => chooseBranch(e.target.value)}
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
          <ReviewRound
            key={JSON.stringify([id, branch])}
            stream={stream.filter((e) => reviewBranch(e) === branch)}
            run={run}
            live={
              !replay &&
              attempt === attempts.at(-1) &&
              attempt?.status === "running"
            }
          />
        </>
      )}
      {tab !== "Activity" && tab !== "Reviews" && (
        <div key={tab} className="content">
          {tab === "Iterations" && (
            <Iterations
              step={step}
              events={events.filter(
                (e) => e.stepId === step.id && !restricted(e),
              )}
              snapshot={run.snapshot}
              onOpenGraph={open}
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
                value={run.inputs ?? run.snapshot?.inputs}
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
                value={attempt?.workspace ?? run.workspace?.path}
              />
              <Field
                label="Branch"
                value={attempt?.branch ?? run.workspace?.branch}
              />
              <Field label="Execution profile" value={attempt?.profile} />
              {attempt?.resources && (
                <Field label="Allowed resources" value={attempt.resources} />
              )}
              {script?.command && (
                <Field label="Command" value={script.command} />
              )}
              {script?.typescript && (
                <>
                  <Field
                    label="Input mapping"
                    value={
                      hidden(script.typescript)
                        ? script.typescript
                        : script.typescript?.inputs
                    }
                  />
                  {/* The source frozen for this Run: inline, or a captured file. */}
                  {script.scriptFile ? (
                    <Field
                      label={script.scriptFile}
                      value={run.snapshot?.files?.[script.scriptFile]}
                    />
                  ) : (
                    <Field label="Script" value={script.script} />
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
      {attempt?.routing && (
        <div className="next">
          <h3>Next Step</h3>
          {redact(attempt.routing)}
        </div>
      )}
    </aside>
  );
}
