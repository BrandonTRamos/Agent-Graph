import { LoopPause } from "./Iterations";
import { Approval } from "./Approval";
import React, { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import {
  GitBranch,
  Play,
  LayoutDashboard,
  Activity,
  Inbox,
  ArrowLeft,
} from "lucide-react";
import { useService, type Run, type Action } from "./service";
import { Projects, WorkspacePanel } from "./Projects";
import { WorkflowForm } from "./WorkflowForm";
import {
  Status,
  Time,
  capitalize,
  title,
  projectOf,
  workflowOf,
} from "./presentation";
import { Dashboard, type View } from "./Dashboard";
import "./style.css";

const Inspector = React.lazy(() => import("./Inspector"));
const actions: Partial<Record<Run["status"], Action[]>> = {
  running: ["pause", "cancel"],
  paused: ["resume", "cancel"],
  cancelled: ["retry"],
  failed: ["retry"],
};

function App() {
  const { runs, events, connected, disabled, error, act } = useService();
  const [selected, select] = useState<{ id: number; step?: string }>();
  const [project, filter] = useState("");
  const [view, navigate] = useState<View>("Dashboard");
  const projects = [...new Set(runs.map(projectOf))].sort();
  const visible = runs.filter((r) => !project || projectOf(r) === project);
  const run = runs.find((r) => r.id === selected?.id);
  useEffect(() => {
    function back(event: KeyboardEvent) {
      if (event.key === "Escape" && !event.defaultPrevented) select(undefined);
    }
    window.addEventListener("keydown", back);
    return () => window.removeEventListener("keydown", back);
  }, []);
  const open = (id: number, step?: string) => select({ id, step });
  const pages = { Dashboard: LayoutDashboard, Inbox, Runs: Activity };
  return (
    <>
      {!run && (
        <nav>
          <div className="brand">
            <GitBranch />
            <span>Agent Graph</span>
          </div>
          {(Object.keys(pages) as View[]).map((page) => {
            const Icon = pages[page];
            return (
              <button
                key={page}
                aria-current={view === page}
                title={page}
                onClick={() => navigate(page)}
              >
                <Icon />
                <span>{page}</span>
              </button>
            );
          })}
          <div className="project-list">
            <h3>Projects</h3>
            {["", ...projects].map((name) => (
              <button
                key={name}
                title={name || "All projects"}
                aria-current={name === project}
                onClick={() => filter(name)}
              >
                <i />
                {name || "All projects"}
              </button>
            ))}
          </div>
        </nav>
      )}
      <main>
        {run && (
          <header>
            <button
              aria-label={view}
              title={view + " (Esc)"}
              onClick={() => select(undefined)}
            >
              <ArrowLeft />
            </button>
            <div className="copy">
              <small>
                {projectOf(run)} / {workflowOf(run)} / Run #{run.id}
              </small>
              <h1>{title(run)}</h1>
            </div>
            <Status value={run.status} />
            {actions[run.status]
              ?.filter(
                (op) =>
                  op !== "resume" ||
                  (!run.authorization?.pending && !run.loopPause),
              )
              .filter((op) => op !== "retry" || !run.workspace?.cleaned)
              .map((op) => (
                <button
                  className={"btn " + op}
                  key={op}
                  disabled={disabled}
                  onClick={() => act({ op, id: run.id })}
                >
                  {capitalize(op)}
                </button>
              ))}
          </header>
        )}
        <header hidden={!!run}>
          <h1>{view}</h1>
          <select
            aria-label="Project"
            value={project}
            onChange={(e) => filter(e.target.value)}
          >
            <option value="">All projects</option>
            {projects.map((name) => (
              <option key={name}>{name}</option>
            ))}
          </select>
          <WorkflowForm events={events} disabled={disabled} onStart={open} />
          <form
            onSubmit={async (e) => {
              e.preventDefault();
              const seconds = Number(
                new FormData(e.currentTarget).get("seconds"),
              );
              const id = await act({ op: "start", seconds });
              if (id) open(id);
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
            <button className="btn primary" disabled={disabled}>
              <Play />
              Start Run
            </button>
          </form>
        </header>
        {!run && <Projects connected={connected} select={open} />}
        {run && <WorkspacePanel key={run.id} run={run} connected={connected} />}
        {!connected && (
          <p role="alert">
            Reconnecting to the local service. Check agent-graph.service if this
            continues.
          </p>
        )}
        {error && <p role="alert">{error}</p>}
        {run?.loopPause && (
          <LoopPause
            key={run.loopPause.id}
            run={run}
            disabled={disabled}
            act={act}
          />
        )}
        {run?.authorization?.pending && (
          <Approval
            key={run.authorization.pending.id}
            run={run}
            disabled={disabled}
            act={act}
          />
        )}
        {run ? (
          <React.Suspense fallback={<p className="empty">Loading graph…</p>}>
            <Inspector
              initial={selected?.step}
              key={run.id}
              run={run}
              events={events.filter((e) => e.runId === run.id)}
            />
          </React.Suspense>
        ) : (
          <Dashboard view={view} runs={visible} open={open} />
        )}
        <footer>
          <Status value={connected ? "connected" : "offline"} />
          {run && (
            <>
              Coordinator · {run.coordinator} <Time at={run.startedAt} />
              {run.finishedAt && (
                <>
                  {" "}
                  – <Time at={run.finishedAt} />
                </>
              )}
            </>
          )}
        </footer>
      </main>
    </>
  );
}
createRoot(document.getElementById("root")!).render(<App />);
