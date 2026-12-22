import { useEffect, useMemo, useState } from "react";
import { ChevronRight, Layers, Timer, ShieldCheck } from "lucide-react";
import {
  capitalize,
  projectOf,
  workflowOf,
  title,
  Status,
  Time,
} from "./presentation";
import { redact } from "./evidence";
import { useSummary } from "./useSummary";
import { deciding, question } from "./words";
import type { Activity, Run } from "./service";

export type View = "Dashboard" | "Workflows" | "Inbox" | "Runs" | "Projects";
interface Entry {
  run: Run;
  decision?: { title: string; stepId: string };
}
type Open = (id: number, step?: string) => void;

export function attentionEntries(runs: Run[]) {
  return runs.flatMap<Entry>((run) => {
    const { stepId } = run.authorization?.pending ?? {};
    const asked = question(run);
    return stepId && asked
      ? [{ run, decision: { title: asked, stepId } }]
      : run.decisions?.length
        ? run.decisions.map((decision) => ({ run, decision }))
        : run.status === "paused"
          ? [{ run }]
          : [];
  });
}

// The time now, kept fresh enough to count minutes.
function useNow() {
  const [now, tick] = useState(() => Date.now());
  useEffect(() => {
    const timer = setInterval(() => tick(Date.now()), 30_000);
    return () => clearInterval(timer);
  }, []);
  return now;
}

const none: Activity[] = [];

function Row({
  run,
  decision,
  events,
  project,
  now,
  open,
}: Entry & { events: Activity[]; project: string; now: number; open: Open }) {
  const { activity, pass, progress } = useSummary(run, events);
  const Icon = decision ? ShieldCheck : run.seconds ? Timer : Layers;
  return (
    <button className="summary" onClick={() => open(run.id, decision?.stepId)}>
      <span className="symbol">
        <Icon />
      </span>
      <span className="copy">
        <b>{redact(title(run))}</b>{" "}
        <span className="activity">
          {decision ? deciding(decision.title) : activity}
        </span>{" "}
        {pass && <small>{pass}</small>}{" "}
        <small title={redact(projectOf(run))}>
          {redact(project)} · #{run.id} · {redact(workflowOf(run))}
        </small>
      </span>{" "}
      {decision ? (
        <>
          <span className="spoken">{capitalize(run.status)}</span>{" "}
          <span className="btn">Review</span>
        </>
      ) : (
        <Status value={run.status} />
      )}{" "}
      <span className="facts">
        {progress && <small>{progress}</small>}{" "}
        {run.finishedAt != null ? (
          <Time at={run.finishedAt} now={now} />
        ) : (
          <small>
            Started <Time at={run.startedAt} now={now} />
          </small>
        )}
      </span>
      <ChevronRight />
    </button>
  );
}

function List({
  label,
  entries,
  ...row
}: {
  label: string;
  entries: Entry[];
  events: Map<number, Activity[]>;
  labels: Map<string, string>;
  now: number;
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
        {entries.map(({ run, decision }) => (
          <Row
            key={JSON.stringify([run.id, decision])}
            run={run}
            decision={decision}
            events={row.events.get(run.id) ?? none}
            project={row.labels.get(projectOf(run)) ?? projectOf(run)}
            now={row.now}
            open={row.open}
          />
        ))}
      </div>
    </section>
  );
}

export function Dashboard({
  view,
  runs,
  events,
  labels,
  open,
}: {
  view: View;
  runs: Run[];
  events: Activity[];
  // A short name for each project path.
  labels: Map<string, string>;
  open: Open;
}) {
  const now = useNow();
  const byRun = useMemo(() => {
    const byRun = new Map<number, Activity[]>();
    for (const e of events) {
      const own = byRun.get(e.runId);
      if (own) own.push(e);
      else byRun.set(e.runId, [e]);
    }
    return byRun;
  }, [events]);
  const row = { events: byRun, labels, now, open };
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
        <List label="Needs attention" entries={decisions} {...row} />
      )}
      {view === "Dashboard" && (
        <>
          <List
            label="Active runs"
            entries={entries.filter(({ run }) =>
              ["running", "waiting"].includes(run.status),
            )}
            {...row}
          />
          <List label="Recent runs" entries={recent} {...row} />
        </>
      )}
      {view === "Runs" && (
        <List label="Run history" entries={entries} {...row} />
      )}
    </div>
  );
}
