import { Projects, WorkspacePanel } from "./Projects";
import React, { useState } from "react";
import { createRoot } from "react-dom/client";
import {
  GitBranch,
  Play,
  Timer,
  CheckCircle2,
  Clock3,
  Activity as Pulse,
  Monitor,
  ListChecks,
} from "lucide-react";
import { useService, type Run, type Activity, type Action } from "./service";
import "./style.css";
import { WorkflowForm } from "./WorkflowForm";

const labels: Record<string, string> = {
  workspaceCleaned: "Workspace cleaned",
  workspaceRecovered: "Workspace recovered",
  paused: "Run paused",
  resumed: "Run resumed",
  cancelled: "Run cancelled",
  retried: "Run retried",
  started: "Run started",
  stepSucceeded: "Step finished",
  failed: "Step failed",
  routed: "Route selected",
  succeeded: "Run succeeded",
};
const capitalize = (value: string) => value[0].toUpperCase() + value.slice(1);
const date = new Intl.DateTimeFormat(undefined, {
  month: "short",
  day: "numeric",
  hour: "numeric",
  minute: "2-digit",
  second: "2-digit",
});

function Time({ at }: { at: number }) {
  return (
    <time
      dateTime={new Date(at).toISOString()}
      title={new Date(at).toISOString()}
    >
      {date.format(at)}
    </time>
  );
}
function Status({ value }: { value: string }) {
  return (
    <span className={"status " + value}>
      <i />
      {capitalize(value)}
    </span>
  );
}

const actions: Record<Run["status"], Action[]> = {
  running: ["pause", "cancel"],
  paused: ["resume", "cancel"],
  cancelled: ["retry"],
  failed: ["retry"],
  succeeded: [],
};

function Steps({ run }: { run: Run }) {
  return (
    <section>
      <h3>
        <ListChecks />
        Steps
      </h3>
      {run.steps.map((step) => (
        <article key={step.id}>
          <div className="row">
            {step.id === "wait" ? <Timer /> : <CheckCircle2 />}
            <strong>{capitalize(step.id)}</strong>
            <code>ID · {step.id}</code>
            <span className="end">Host · {step.host}</span>
          </div>
          {step.attempts.length === 0 && (
            <p>
              {run.status === "succeeded"
                ? "Skipped"
                : run.status === "running"
                  ? "Waiting to start"
                  : "Not started"}
            </p>
          )}
          {step.attempts.map((a) => (
            <div className="attempt" key={a.number}>
              <div className="row">
                <b>Attempt {a.number}</b>
                <Status value={a.status} />
              </div>
              <p>
                Started <Time at={a.startedAt} /> ·{" "}
                {a.finishedAt ? "Ended" : "Due"}{" "}
                <Time at={a.finishedAt ?? a.dueAt} />
              </p>
              {a.error && <p role="alert">{a.error}</p>}
              {a.prompt && <p>{a.prompt}</p>}
              {a.outputs && (
                <div className="output">
                  <span>Outputs</span>
                  {JSON.stringify(a.outputs)}
                </div>
              )}
              {a.output && (
                <div className="output">
                  <span>Output</span> {a.output}
                </div>
              )}
            </div>
          ))}
        </article>
      ))}
    </section>
  );
}

function Timeline({ events }: { events: Activity[] }) {
  return (
    <section>
      <h3>
        <Pulse />
        Activity
      </h3>
      <ol>
        {events.map((event) => (
          <li key={event.seq}>
            <Time at={event.at} />
            <strong>
              {labels[event.kind] ?? event.kind}
              {event.kind === "routed" &&
                " · " +
                  JSON.stringify(event.conditions) +
                  " → " +
                  (event.to ?? "End")}
              {event.remainingEffects?.length === 0 &&
                " · No remaining effects"}
            </strong>
            <span>
              {event.stepId} · Attempt {event.attempt}
            </span>
          </li>
        ))}
      </ol>
    </section>
  );
}

function Dashboard() {
  const { runs, events, connected, disabled, error, act } = useService();
  const [selected, select] = useState<number>();
  const run = runs.find((r) => r.id === selected) ?? runs[0];
  return (
    <>
      <aside>
        <h2>
          <GitBranch />
          Agent Graph
        </h2>
        <h3>
          <Clock3 />
          Runs <span className="end">{runs.length}</span>
        </h3>
        <nav>
          {runs.map((r) => (
            <button
              key={r.id}
              aria-current={run?.id === r.id}
              onClick={() => select(r.id)}
            >
              <span className="row">
                <strong>
                  {r.snapshot?.definition.name ?? "Wait · " + r.seconds + " s"}
                </strong>
                <code className="end">#{r.id}</code>
              </span>
              <Status value={r.status} />
            </button>
          ))}
        </nav>
        <div className="connection" role="status">
          <Status value={connected ? "connected" : "offline"} />
        </div>
      </aside>
      <main>
        <header>
          <h1>Dashboard</h1>
          <WorkflowForm disabled={disabled} onStart={select} />
          <form
            onSubmit={async (e) => {
              e.preventDefault();
              const seconds = Number(
                new FormData(e.currentTarget).get("seconds"),
              );
              const id = await act({ op: "start", seconds });
              if (id) select(id);
            }}
          >
            <label>
              Wait{" "}
              <input
                name="seconds"
                type="number"
                min={1}
                max={86400}
                required
                defaultValue={30}
              />{" "}
              s
            </label>
            <button className="primary" disabled={disabled}>
              <Play /> Start Run
            </button>
          </form>
        </header>
        <Projects connected={connected} select={select} />
        {!connected && (
          <p role="alert">
            Reconnecting to the local service. Check agent-graph.service if this
            continues.
          </p>
        )}
        {error && <p role="alert">{error}</p>}
        {run ? (
          <div className="details" key={run.id}>
            <div className="row">
              <h1>Run #{run.id}</h1>
              <Status value={run.status} />
              <div className="end row">
                {actions[run.status]
                  .filter((op) => op !== "retry" || !run.workspace?.cleaned)
                  .map((op) => (
                    <button
                      key={op}
                      className={op}
                      disabled={disabled}
                      onClick={() => act({ op, id: run.id })}
                    >
                      {capitalize(op)}
                    </button>
                  ))}
              </div>
            </div>
            {run.status === "paused" && (
              <p className="notice">
                {run.steps[run.current ?? 0].attempts.at(-1)?.status ===
                "running"
                  ? "Wait still running. "
                  : ""}
                Resume to allow the next Step to start.
              </p>
            )}
            {run.remainingEffects && (
              <p className="notice">
                {run.remainingEffects.join(", ") || "No remaining effects"}
              </p>
            )}
            <div className="meta">
              <Monitor /> Coordinator · {run.coordinator}{" "}
              <span>
                Started <Time at={run.startedAt} />
              </span>
              {run.finishedAt && (
                <span>
                  Ended <Time at={run.finishedAt} />
                </span>
              )}
            </div>
            <WorkspacePanel run={run} connected={connected} />
            <Steps run={run} />
            <Timeline events={events.filter((e) => e.runId === run.id)} />
          </div>
        ) : (
          <div className="empty">
            <Timer />
            <h1>Start your first Run</h1>
            <p>
              Choose how long to wait. You can close the app while the service
              works.
            </p>
          </div>
        )}
      </main>
    </>
  );
}
createRoot(document.getElementById("root")!).render(<Dashboard />);
