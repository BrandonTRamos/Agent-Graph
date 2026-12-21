import React from "react";
import {
  ChevronRight,
  Layers,
  Timer,
  ShieldCheck,
  AudioLines,
  CodeXml,
} from "lucide-react";
import {
  capitalize,
  reason,
  projectOf,
  workflowOf,
  title,
  Status,
  Time,
} from "./presentation";
import { hidden, redact, restricted } from "./evidence";
import { latest, statusOf as stateOf } from "./canvas/runState";
import type { Run, Step } from "./service";

export type View = "Dashboard" | "Workflows" | "Inbox" | "Runs" | "Projects";
interface Entry {
  run: Run;
  decision?: { title: string; stepId: string };
}
type Open = (id: number, step?: string) => void;

function stepName(snapshot: Run["snapshot"], id: string) {
  const step = snapshot?.definition.steps?.find((step) => step.id === id);
  return redact((!hidden(step) && step?.name) || id);
}

function laneTitle(step: Step, snapshot: Run["snapshot"]): string {
  const name = stepName(snapshot, step.id);
  const iterations = step.iterations ?? [];
  const child = iterations.at(-1);
  if (!child || restricted(child)) return name;

  const pass = name + " · Pass " + iterations.length;
  const inner =
    child.steps.find(
      (s) => !restricted(s) && stateOf(child, s) === "running",
    ) ?? child.steps[child.current ?? 0];
  if (!inner || restricted(inner)) return pass;
  const attempt = inner.attempts.at(-1);
  if (attempt && restricted(attempt)) return pass;
  return (
    pass +
    " · " +
    laneTitle(inner, child.snapshot ?? snapshot?.children?.[step.id])
  );
}

export function attentionEntries(runs: Run[]) {
  return runs.flatMap<Entry>((run) =>
    run.authorization?.pending
      ? [
          {
            run,
            decision: {
              title:
                run.authorization.pending.kind === "start"
                  ? "Review execution"
                  : run.authorization.pending.kind === "fullAccess"
                    ? "Authorize Full access"
                    : "Review gate · " +
                      stepName(run.snapshot, run.authorization.pending.stepId),
              stepId: run.authorization.pending.stepId,
            },
          },
        ]
      : run.decisions?.length
        ? run.decisions.map((decision) => ({ run, decision }))
        : run.status === "paused"
          ? [{ run }]
          : [],
  );
}

function List({
  label,
  entries,
  open,
}: {
  label: string;
  entries: Entry[];
  open: Open;
}) {
  return (
    <section>
      <h2>
        {label} <span className="count">{entries.length}</span>
      </h2>
      <div className="box">
        {!entries.length && (
          <p className="empty">
            {label === "Needs attention"
              ? "No pending decisions"
              : "No " + label.toLowerCase()}
          </p>
        )}
        {entries.map(({ run, decision }) => {
          const active = run.steps.filter(
            (step) => stateOf(run, step) === "running",
          );
          // Steps a successful Run passed by count as done; a failed Run's
          // unreached Steps do not.
          const completed = run.steps.filter((step) => {
            const state = stateOf(run, step);
            return (
              state === "succeeded" ||
              (state === "skipped" && run.status === "succeeded")
            );
          }).length;
          const name = redact(decision?.title ?? title(run));
          const Icon = decision ? ShieldCheck : run.seconds ? Timer : Layers;
          return (
            <div
              className={active.length > 1 ? "entry expanded" : "entry"}
              key={JSON.stringify([run.id, decision])}
            >
              <button
                className="summary"
                onClick={() => open(run.id, decision?.stepId)}
              >
                <span className="symbol">
                  <Icon />
                </span>
                <span className="copy">
                  <b>{name}</b>{" "}
                  <small>
                    {projectOf(run)} · #{run.id} · {workflowOf(run)}
                  </small>
                </span>{" "}
                {!decision &&
                  run.status === "running" &&
                  run.steps.length > 0 && (
                    <small className="run-progress">
                      {completed} / {run.steps.length} steps
                    </small>
                  )}{" "}
                {decision ? (
                  <>
                    <span className="spoken">{capitalize(run.status)}</span>{" "}
                    <span className="btn">Review</span>
                  </>
                ) : (
                  <Status value={run.status} />
                )}{" "}
                <Time at={run.finishedAt ?? run.startedAt} />
                <ChevronRight />
              </button>
              {!decision && active.length > 0 && (
                <div className="lanes">
                  {active.map((step) => (
                    <button
                      key={step.id}
                      className="lane"
                      onClick={() => open(run.id, step.id)}
                    >
                      <CodeXml />
                      <b>{laneTitle(step, run.snapshot)}</b>{" "}
                      <span className="copy">{reason(latest(step))}</span>
                      <AudioLines />
                      <ChevronRight />
                    </button>
                  ))}
                </div>
              )}
            </div>
          );
        })}
      </div>
    </section>
  );
}

export function Dashboard({
  view,
  runs,
  open,
}: {
  view: View;
  runs: Run[];
  open: Open;
}) {
  const decisions = attentionEntries(runs);
  const entries = runs.map((run) => ({ run }));
  const recent = entries.filter(
    ({ run }) => !["running", "paused", "waiting"].includes(run.status),
  );
  recent.sort(
    (a, b) =>
      (b.run.finishedAt ?? b.run.startedAt) -
      (a.run.finishedAt ?? a.run.startedAt),
  );
  return (
    <div className="dashboard">
      {view !== "Runs" && (
        <List label="Needs attention" entries={decisions} open={open} />
      )}
      {view === "Dashboard" && (
        <>
          <List
            label="Active runs"
            entries={entries.filter(({ run }) =>
              ["running", "waiting"].includes(run.status),
            )}
            open={open}
          />
          <List label="Recent runs" entries={recent} open={open} />
        </>
      )}
      {view === "Runs" && (
        <List label="Run history" entries={entries} open={open} />
      )}
    </div>
  );
}
