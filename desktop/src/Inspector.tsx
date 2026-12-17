import { SessionControls } from "./Session";
import { Iterations } from "./Iterations";
import React, { useState, useEffect, useLayoutEffect, useRef } from "react";
import {
  Time,
  Status,
  capitalize,
  stateOf,
  latest,
  reason,
} from "./presentation";
import { RunGraph, skipReason } from "./RunGraph";
import { evidence, redact, restricted } from "./evidence";
import type { Run, Activity, Step, Attempt } from "./service";

const labels: Record<string, string> = {
  sessionStarted: "Agent turn started",
  sessionWaiting: "Waiting for a response",
  sessionAction: "Session action",
  sessionBusy: "Processing response",
  sessionFinished: "Session stopped",
  agentMessage: "Agent message",
  agentTool: "Tool request",
  agentTerminal: "Terminal",
  agentChanges: "Workspace changes",
  agentToolResult: "Tool result",
  agentResult: "Agent result",
  callSucceeded: "Subworkflow finished",
  loopEvaluated: "Loop evaluated",
  loopExtended: "Loop extended",
  approvalRequested: "Approval requested",
  approved: "Approved",
  rejected: "Rejected",
  workspaceCleaned: "Workspace cleaned",
  workspaceRecovered: "Workspace recovered",
  paused: "Run paused",
  resumed: "Run resumed",
  cancelled: "Run cancelled",
  retried: "Run retried",
  started: "Run started",
  branchStepStarted: "Branch Step started",
  branchStepSucceeded: "Branch Step finished",
  branchFailed: "Branch failed",
  branchCancelled: "Branch cancelled",
  branchSucceeded: "Branch finished",
  milestoneReached: "Milestone reached",
  stepFailed: "Step failed · recovery route selected",
  githubProgress: "GitHub requirements updated",
  githubFinished: "GitHub operation finished",
  scriptFinished: "TypeScript finished",
  deploymentAbsent: "Deployment confirmed absent",
  deploymentChecking: "Checking deployment status",
  deploymentVerified: "Deployment verified",
  deploymentRequested: "Deployment requested",
  deploymentFailed: "Deployment failed",
  deploymentUnknown: "Deployment outcome unknown",
  commandOutput: "Command output",
  retryScheduled: "Retry scheduled",
  interventionRequired: "Human intervention required",
  verifyingWrite: "Checking remote outcome",
  writeConfirmed: "Remote write confirmed",
  reattachingSession: "Reconnecting to session",
  sessionReattached: "Session reconnected",
  operationRecovered: "Resuming read",
  operationFinished: "Operation finished",
  commandFinished: "Command finished",
  stepStarted: "Step started",
  stepSucceeded: "Step finished",
  routed: "Route selected",
  failed: "Step failed",
  succeeded: "Run succeeded",
};
export default function Inspector({
  run,
  events,
  initial,
}: {
  run: Run;
  events: Activity[];
  initial?: string;
}) {
  const [selected, select] = useState(
    () =>
      initial ??
      run.authorization?.pending?.stepId ??
      run.steps.find((s) => latest(s)?.status === "failed")?.id ??
      run.steps.find((s) => latest(s)?.status === "running")?.id ??
      run.steps[0]?.id,
  );
  const step = run.steps.find((s) => s.id === selected);
  const [width, resize] = useState(
    () => Number(localStorage.getItem("execution-width")) || 44,
  );
  useEffect(() => {
    localStorage.setItem("execution-width", String(width));
  }, [width]);
  useEffect(() => {
    function move(event: KeyboardEvent) {
      if (!event.altKey || !["ArrowUp", "ArrowDown"].includes(event.key))
        return;
      event.preventDefault();
      const index = run.steps.findIndex((s) => s.id === selected);
      const target = run.steps[index + (event.key === "ArrowUp" ? -1 : 1)];
      if (target) select(target.id);
    }
    window.addEventListener("keydown", move);
    return () => window.removeEventListener("keydown", move);
  }, [run.steps, selected]);
  if (!step) return <p className="empty">Steps unavailable</p>;
  return (
    <>
      {run.decisions
        ?.filter((d) => d.stepId === selected)
        .map((d) => (
          <p key={d.title} className="notice">
            {d.title}
          </p>
        ))}
      {run.status === "paused" &&
        !run.authorization?.pending &&
        !run.loopPause &&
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
          {run.remainingEffects.join(", ") || "No remaining effects"}
        </p>
      )}
      <div
        className="split"
        style={{
          gridTemplateColumns: `clamp(250px,${width}%,100% - 310px) 1px minmax(0,1fr)`,
        }}
      >
        <RunGraph
          run={run}
          events={events}
          selected={selected}
          select={select}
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
        <Panel key={step.id} run={run} step={step} events={events} />
      </div>
    </>
  );
}

const attemptId = (a: Attempt) => [a.iteration ?? 1, a.number].join("/");
function Field({ label, value }: { label: string; value: unknown }) {
  return (
    <div>
      <h3>{label}</h3>
      <pre>{evidence(value)}</pre>
    </div>
  );
}

function Recovery({ value }: { value?: Attempt["recovery"] }) {
  if (!value || restricted(value)) return null;
  return (
    <p>
      {redact(value.category)} · {redact(value.nextAction)}
      {value.retryAt == null && value.resetAt != null && (
        <>
          {" "}
          · Reset <Time at={value.resetAt} />
        </>
      )}
      {value.retryAt != null && (
        <>
          {" "}
          · Retry scheduled for <Time at={value.retryAt} />
        </>
      )}
    </p>
  );
}

function Event({ event: e }: { event: Activity }) {
  if (restricted(e)) return <article>Restricted</article>;
  return (
    <article>
      <Time at={e.at} /> {redact(e.message ?? labels[e.kind] ?? e.kind)}
      {e.callPath?.map((call, i) => (
        <p key={i}>
          {call.file} · Iteration {call.iteration} · {call.stepId} · Attempt{" "}
          {call.attempt}
        </p>
      ))}
      {e.kind === "loopEvaluated" && (
        <p>
          Iteration {e.iteration} · {redact(e.reason ?? "")}
        </p>
      )}
      {e.scope && <small> · Attempt {e.attempt}</small>}
      {e.actor && (
        <p>
          {e.actor}
          {e.scope && " · " + e.scope}
          {e.remember && " · Remembered"}
          {e.reason && " · " + redact(e.reason)}
        </p>
      )}
      {e.branchId && (
        <p>
          {redact(e.branchId)} · {redact(e.branchStepId ?? "")} · Attempt{" "}
          {e.branchAttempt}
          {e.milestone && " · " + redact(e.milestone)}
        </p>
      )}
      {e.error && <p role="alert">{redact(e.error)}</p>}
      {e.callPath && <Recovery value={e.recovery} />}
      {e.data !== undefined && <pre>{evidence(e.data)}</pre>}
      {e.github !== undefined && <Field label="GitHub" value={e.github} />}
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
          {e.conditions && <Field label="Conditions" value={e.conditions} />}
          <p>→ {e.to ?? "End"}</p>
        </>
      )}
    </article>
  );
}

const tabs = ["Activity", "Data", "Changes", "Details"];

function Panel({
  run,
  step,
  events,
}: {
  run: Run;
  step: Step;
  events: Activity[];
}) {
  const [tab, show] = useState("Activity");
  const [selected, choose] = useState<string>();
  const [following, follow] = useState(true);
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
      (step.iterations || (e.iteration ?? 1) === (attempt?.iteration ?? 1)),
  );
  const script = run.snapshot?.definition.steps?.find(
    (s) => s.id === step.id && s.typescript,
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
        <div className="row">
          <h1 className="copy">{capitalize(step.id)}</h1>
          <Status value={attempt?.status ?? stateOf(run, step)} />
        </div>
        <small>Host · {step.host}</small>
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
          (!attempt && skipReason(run, step, events))}
      </div>
      <div className="tabs row">
        {(step.iterations ? [...tabs, "Iterations"] : tabs).map((name) => (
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
          <Event key={e.seq} event={e} />
        ))}
        {attempt?.session && attempt.status === "running" && (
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
      {tab !== "Activity" && (
        <div key={tab} className="content">
          {tab === "Iterations" && (
            <Iterations
              step={step}
              events={events.filter(
                (e) => e.stepId === step.id && !restricted(e),
              )}
              snapshot={run.snapshot}
            />
          )}
          {tab === "Data" && (
            <>
              <Field
                label="Resolved inputs and sources"
                value={attempt?.inputs ?? attempt?.resources?.inputs}
              />
              <Field label="Run inputs" value={run.snapshot?.inputs} />
              <Field label="Prompt" value={attempt?.prompt} />
              <Field
                label="Validated outputs"
                value={attempt?.outputs ?? attempt?.output ?? undefined}
              />
            </>
          )}
          {tab === "Changes" && (
            <>
              {stream
                .filter((e) => e.kind === "agentChanges" && !restricted(e))
                .map((e) => (
                  <Field key={e.seq} label="Workspace" value={e.data} />
                ))}
              <Field label="Diff" value={attempt?.diff} />
              <Field label="Artifacts" value={attempt?.artifacts} />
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
              {run.snapshot?.definition.steps?.find((s) => s.id === step.id)
                ?.command && (
                <Field
                  label="Command"
                  value={
                    run.snapshot.definition.steps.find((s) => s.id === step.id)
                      ?.command
                  }
                />
              )}
              {script?.scriptFile && (
                <>
                  <Field
                    label="Input mapping"
                    value={script.typescript?.inputs}
                  />
                  <Field
                    label={script.scriptFile}
                    value={run.snapshot?.files?.[script.scriptFile]}
                  />
                </>
              )}
              {attempt?.deployment && (
                <Field label="Deployment" value={attempt.deployment} />
              )}
              <Field label="Nested call" value={attempt?.subworkflow} />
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
          <h3>Next step</h3>
          {redact(attempt.routing)}
        </div>
      )}
    </aside>
  );
}
