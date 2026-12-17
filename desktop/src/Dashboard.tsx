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
  reason,
  latest,
  projectOf,
  workflowOf,
  title,
  Status,
  Time,
} from "./presentation";
import type { Run } from "./service";

export type View = "Dashboard" | "Inbox" | "Runs";
interface Entry {
  run: Run;
  decision?: { title: string; stepId: string };
}
type Open = (id: number, step?: string) => void;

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
            (step) => latest(step)?.status === "running",
          );
          const name = decision?.title ?? title(run);
          const Icon = decision ? ShieldCheck : run.seconds ? Timer : Layers;
          return (
            <div
              className={active.length > 1 ? "entry expanded" : "entry"}
              key={JSON.stringify([run.id, decision])}
            >
              <button
                className="summary"
                aria-label={name}
                onClick={() => open(run.id, decision?.stepId)}
              >
                <span className="symbol">
                  <Icon />
                </span>
                <span className="copy">
                  <b>{name}</b>
                  <small>
                    {projectOf(run)} · #{run.id} · {workflowOf(run)}
                  </small>
                </span>
                {decision ? (
                  <span className="btn">Review</span>
                ) : (
                  <Status value={run.status} />
                )}
                <Time at={run.finishedAt ?? run.startedAt} />
                <ChevronRight />
              </button>
              {!decision && active.length > 0 && (
                <div className="lanes">
                  {active.map((step) => (
                    <button
                      key={step.id}
                      className="lane"
                      aria-label={step.id}
                      onClick={() => open(run.id, step.id)}
                    >
                      <CodeXml />
                      <b>{step.id}</b>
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
  const decisions = runs.flatMap<Entry>((run) =>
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
                    : "Review gate · " + run.authorization.pending.stepId,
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
