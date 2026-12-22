import { Notifications } from "./Notifications";
import { LoopPause } from "./Iterations";
import { Approval } from "./Approval";
import React, { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import {
  GitBranch,
  FolderGit2,
  Workflow,
  LayoutDashboard,
  Activity as ActivityIcon,
  Inbox,
  ArrowLeft,
} from "lucide-react";
import { useService, type Run, type Activity, type Action } from "./service";
import { WorkflowsView } from "./WorkflowsView";
import { Projects, WorkspacePanel, useProjects } from "./Projects";
import { WorkflowForm, type EditorHandle } from "./WorkflowForm";
import {
  Status,
  Time,
  capitalize,
  title,
  projectOf,
  workflowOf,
} from "./presentation";
import { Announcer } from "./Announcer";
import { Dashboard, attentionEntries, type View } from "./Dashboard";
import "./style.css";
import { Modes, Scrubber } from "./Replay";
import { atEvent } from "./replayState";
import { restricted, visibleActivity } from "./evidence";
import { projectLabels } from "./words";
import "./shell.css";
import { Bottom, Tools, useLayout, Resize } from "./Layout";

const Inspector = React.lazy(() => import("./Inspector"));
const actions: Partial<Record<Run["status"], Action[]>> = {
  running: ["pause", "cancel"],
  paused: ["resume", "cancel"],
  cancelled: ["retry"],
  failed: ["retry"],
};

function interrupted(run: Run): boolean {
  const step = run.steps[run.current ?? 0];
  const child = step?.iterations?.at(-1);
  return child
    ? interrupted(child)
    : step?.attempts.at(-1)?.recovery?.category === "sessionUnavailable";
}

function App() {
  const { runs, events, connected, disabled, error, act } = useService();
  const [selected, select] = useState<{
    id: number;
    step?: string;
    event?: Activity;
  }>();
  const [project, filter] = useState("");
  const [view, navigate] = useState<View>("Dashboard");
  const registry = useProjects(connected);
  const projects = [
    ...new Set([...registry.list.map((p) => p.path), ...runs.map(projectOf)]),
  ].sort();
  const labels = projectLabels(projects);
  const label = (path: string) => {
    if (view === "Workflows" && path === "Local") return "Global";
    return labels.get(path) ?? path;
  };
  const visible = runs.filter((r) => !project || projectOf(r) === project);
  const live = runs.find((r) => r.id === selected?.id);
  const [cursor, setCursor] = useState<number>();
  const stream = live ? visibleActivity(live, events) : [];
  const history = stream.filter((e) => !restricted(e));
  const index =
    cursor === undefined ? -1 : history.findIndex((e) => e.seq === cursor);
  const current = history[index];
  const replaying = cursor !== undefined && !!live;
  const visibleEvents = replaying ? history.slice(0, index + 1) : stream;
  const run = live && replaying ? atEvent(live, visibleEvents) : live;
  function seek(i?: number) {
    setCursor(i === undefined ? undefined : history[i]?.seq);
  }
  function backToList() {
    select(undefined);
    setCursor(undefined);
  }
  useEffect(() => {
    function back(event: KeyboardEvent) {
      if (
        event.key === "Escape" &&
        !event.defaultPrevented &&
        !document.querySelector("dialog[open]")
      )
        backToList();
    }
    window.addEventListener("keydown", back);
    return () => window.removeEventListener("keydown", back);
  }, []);
  const open = (id: number, step?: string, event?: Activity) => {
    setCursor(undefined);
    select({ id, step, event });
    if (step) settings.change({ details: true });
  };
  const editor = React.useRef<EditorHandle>(null);
  const step = React.useRef<string>(undefined);
  const source = run?.snapshot?.source;
  const settings = useLayout(live?.id);
  const { layout } = settings;
  const pending = attentionEntries(runs).length;
  const pages = {
    Dashboard: LayoutDashboard,
    Workflows: Workflow,
    Inbox,
    Runs: ActivityIcon,
    Projects: FolderGit2,
  };
  return (
    <>
      {!run && layout.sidebar && (
        <>
          <nav style={{ width: layout.width }}>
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
                  onClick={() => {
                    if (page === "Projects") registry.refresh();
                    navigate(page);
                  }}
                >
                  <Icon />
                  <span>{page}</span>
                  {page === "Inbox" && pending > 0 && (
                    <small className="inbox-count">{pending}</small>
                  )}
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
                  <span>{name ? label(name) : "All projects"}</span>
                </button>
              ))}
            </div>
          </nav>
          <Resize {...settings} />
        </>
      )}
      {live && <Announcer key={live.id} run={live} replaying={replaying} />}
      <main className={!layout.details ? "no-details" : ""}>
        {run && (
          <header>
            <button
              aria-label={view}
              title={view + " (Esc)"}
              onClick={backToList}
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
            {!replaying &&
              (run.status === "paused" && interrupted(run)
                ? (["retry", "cancel"] as Action[])
                : actions[run.status]
              )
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
            <Modes
              edit={
                !replaying && source?.file && !disabled
                  ? () =>
                      editor.current?.edit(
                        { project: source.project, file: source.file! },
                        step.current,
                      )
                  : undefined
              }
              replaying={replaying}
              available={history.length}
              seek={seek}
            />
          </header>
        )}
        {current && (
          <Scrubber
            event={current}
            index={index}
            count={history.length}
            seek={seek}
          />
        )}
        <header hidden={!!run} inert={!!run}>
          <h1>{view}</h1>
          <select
            aria-label="Project"
            value={project}
            onChange={(e) => filter(e.target.value)}
          >
            <option value="">All projects</option>
            {projects.map((name) => (
              <option value={name} key={name}>
                {label(name)}
              </option>
            ))}
          </select>
        </header>
        {run && !replaying && (
          <WorkspacePanel key={run.id} run={run} connected={connected} />
        )}
        {!connected && (
          <p role="alert">
            Reconnecting to the local service. Check agent-graph.service if this
            continues.
          </p>
        )}
        {!replaying && error && <p role="alert">{error}</p>}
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
              onSelection={(id) => {
                step.current = id;
              }}
              destination={selected}
              key={run.id}
              run={run}
              events={visibleEvents}
              cursor={current}
            />
          </React.Suspense>
        ) : view === "Workflows" ? (
          <WorkflowsView
            editor={editor}
            connected={connected}
            disabled={disabled}
            project={project}
            registry={registry}
            showProjects={() => {
              filter("");
              navigate("Projects");
            }}
          />
        ) : view === "Projects" ? (
          <Projects
            connected={connected}
            registry={registry}
            filter={project}
            select={open}
            onRegistered={(path) => {
              if (project) filter(path);
            }}
            viewWorkflows={(path) => {
              filter(path);
              navigate("Workflows");
            }}
          />
        ) : (
          <Dashboard
            view={view}
            runs={visible}
            events={events}
            labels={labels}
            open={open}
          />
        )}
        {layout.bottom && run && (
          <Bottom key={run.id} {...settings} events={visibleEvents} />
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
          <Notifications
            runs={runs}
            events={events}
            active={live}
            replaying={replaying}
            open={open}
          />
          <Tools
            {...settings}
            active={run?.id}
            runs={runs}
            open={open}
            back={backToList}
          />
        </footer>
      </main>
      <WorkflowForm
        events={events}
        suspended={replaying}
        ref={editor}
        disabled={disabled || replaying}
        onStart={open}
        onSaved={registry.refresh}
      />
    </>
  );
}
createRoot(document.getElementById("root")!).render(<App />);
