import { useEffect, useState, type RefObject } from "react";
import {
  ChevronRight,
  Pencil,
  Play,
  Plus,
  RefreshCw,
  Search,
  ShieldCheck,
  Workflow as WorkflowIcon,
} from "lucide-react";
import {
  invokeOperation,
  type WorkflowCatalogEntry,
  type WorkflowCatalogResponse,
  type WorkflowCatalogStep,
} from "./service";
import { projectName, type useProjects } from "./Projects";
import type { EditorHandle } from "./WorkflowForm";
import type { Source } from "./editor/definition";
import "./workflows.css";

function sourceKey(source: Source) {
  return JSON.stringify([source.project, source.file]);
}

function scopeName(entry: WorkflowCatalogEntry) {
  return (
    entry.projectName ||
    (entry.source.project ? projectName(entry.source.project) : "Global")
  );
}

function Pipeline({ steps }: { steps: WorkflowCatalogStep[] }) {
  const visible = steps.filter((s) => !s.internal);
  const internal = steps.length - visible.length;
  return (
    <ol className="workflow-pipeline" aria-label="Workflow steps">
      {visible.map((step, i) => (
        <li key={step.id}>
          {i > 0 && <ChevronRight />}
          <span title={step.summary}>
            {step.name || step.id}
            {step.kind === "loop" && (
              <b title="Maximum passes">×{step.loopMaxIterations ?? 5}</b>
            )}
            {step.approval && (
              <ShieldCheck role="img" aria-label="Approval required" />
            )}
          </span>
        </li>
      ))}
      {internal > 0 && (
        <li>
          <small>+{internal} internal</small>
        </li>
      )}
    </ol>
  );
}

type Actions = { editor: RefObject<EditorHandle | null>; disabled: boolean };

function WorkflowCard({
  entry,
  editor,
  disabled,
}: Actions & { entry: WorkflowCatalogEntry }) {
  const { source, steps } = entry;
  return (
    <div className="box summary workflow-card">
      <div className="row">
        <span className="symbol">
          <WorkflowIcon />
        </span>
        <div className="copy">
          <div className="row">
            <b>{entry.name || source.file}</b>
          </div>
          <small title={source.project}>
            {scopeName(entry)} · {source.file}
          </small>
        </div>
        <div className="row">
          <button
            className="btn primary"
            disabled={disabled || !!entry.error}
            onClick={() => editor.current?.openWorkflow(source)}
          >
            <Play />
            Run
          </button>
          <button
            className="btn"
            disabled={disabled}
            onClick={() => editor.current?.edit(source)}
          >
            <Pencil /> Edit
          </button>
          <button
            className="btn"
            disabled={disabled}
            onClick={() => editor.current?.manageAccess(source)}
          >
            <ShieldCheck /> Access
          </button>
        </div>
      </div>
      {entry.description && <p>{entry.description}</p>}
      {entry.error && <p role="alert">{entry.error}</p>}
      {steps.length > 0 && <Pipeline steps={steps} />}
    </div>
  );
}

export function WorkflowsView({
  project,
  registry,
  connected,
  disabled,
  editor,
  showProjects,
}: Actions & {
  project: string;
  registry: ReturnType<typeof useProjects>;
  connected: boolean;
  showProjects: () => void;
}) {
  const [query, setQuery] = useState("");
  const [data, setData] = useState<WorkflowCatalogResponse>();
  const [error, setError] = useState("");
  useEffect(() => {
    if (!connected) return;
    const controller = new AbortController();
    setError("");
    invokeOperation<WorkflowCatalogResponse>("act", {
      operation: { op: "listWorkflows" },
    })
      .then((result) => {
        if (!controller.signal.aborted) setData(result);
      })
      .catch((e) => {
        if (!controller.signal.aborted) setError(String(e));
      });
    return () => controller.abort();
  }, [connected, registry.version]);

  const entries = data?.workflows ?? [];
  const term = query.trim().toLowerCase();
  const matches = entries.filter(
    (e) =>
      (!project || e.scope === "global" || e.source.project === project) &&
      [e.name, e.source.file, scopeName(e), e.description].some((s) =>
        s?.toLowerCase().includes(term),
      ),
  );
  const card = (entry: WorkflowCatalogEntry) => (
    <WorkflowCard
      key={sourceKey(entry.source)}
      entry={entry}
      editor={editor}
      disabled={disabled}
    />
  );
  const selected = registry.list.find((p) => p.path === project);
  return (
    <div className="dashboard workflows">
      <div className="row library-tools">
        <label>
          <Search />
          <input
            type="search"
            placeholder="Filter workflows…"
            aria-label="Filter workflows"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
        </label>
        <button
          className="btn primary"
          disabled={disabled}
          onClick={() => editor.current?.createNew(selected?.path)}
        >
          <Plus /> New Workflow
        </button>
        <button
          className="btn"
          disabled={!connected}
          onClick={registry.refresh}
        >
          <RefreshCw /> Refresh
        </button>
      </div>
      {error && (
        <div role="alert" className="row">
          {error}
          <button
            className="btn"
            disabled={!connected}
            onClick={registry.refresh}
          >
            Retry
          </button>
        </div>
      )}
      {!data && !error && (
        <p className="empty">
          {connected ? "Loading workflows…" : "Waiting for service…"}
        </p>
      )}
      {data && (
        <>
          <section>
            <h2>
              Workflows <span className="count">{matches.length}</span>
            </h2>
            {matches.map(card)}
            {!matches.length && (
              <div className="box empty">
                {term || project ? (
                  "No workflows match this filter."
                ) : (
                  <>
                    <button
                      disabled={disabled}
                      onClick={() => editor.current?.createNew()}
                    >
                      Create a global workflow
                    </button>{" "}
                    or{" "}
                    <button onClick={showProjects}>register a project</button>{" "}
                    to get started.
                  </>
                )}
              </div>
            )}
          </section>
        </>
      )}
    </div>
  );
}
