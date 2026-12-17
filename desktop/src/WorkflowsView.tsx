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

function childSource(
  parent: WorkflowCatalogEntry,
  call: WorkflowCatalogEntry["subworkflows"][number],
): Source {
  return {
    file: call.file,
    project: call.scope === "project" ? parent.source.project : undefined,
  };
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
  bySource,
  editor,
  disabled,
}: Actions & {
  entry: WorkflowCatalogEntry;
  bySource: Map<string, WorkflowCatalogEntry>;
}) {
  const { source, isSubworkflow, usedBy, steps, subworkflows } = entry;
  const children = new Map<string, { source: Source; name: string }>();
  for (const call of subworkflows) {
    if (call.scope === "project" && !source.project) continue;
    const child = childSource(entry, call);
    const key = sourceKey(child);
    if (!children.has(key)) {
      children.set(key, {
        source: child,
        name: bySource.get(key)?.name || call.stepName || call.file,
      });
    }
  }
  return (
    <div className="box summary workflow-card">
      <div className="row">
        <span className="symbol">
          <WorkflowIcon />
        </span>
        <div className="copy">
          <div className="row">
            <b>{entry.name || source.file}</b>
            {isSubworkflow && <span className="helper-badge">Subworkflow</span>}
          </div>
          <small title={source.project}>
            {scopeName(entry)} · {source.file}
          </small>
        </div>
        <div className="row">
          <button
            className={isSubworkflow ? "btn" : "btn primary"}
            disabled={disabled || !!entry.error}
            onClick={() => editor.current?.openWorkflow(source)}
          >
            <Play />
            {isSubworkflow ? "Run directly" : "Run"}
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
      {children.size > 0 && (
        <div className="row workflow-links">
          Includes
          {Array.from(children, ([key, { source: child, name }]) => (
            <button
              key={key}
              disabled={disabled}
              title={"Edit " + child.file}
              onClick={() => editor.current?.edit(child)}
            >
              {name}
            </button>
          ))}
        </div>
      )}
      {usedBy.length > 0 && (
        <span className="used-by">Used by: {usedBy.join(", ")}</span>
      )}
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
  const [showHelpers, setShowHelpers] = useState(false);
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
  const bySource = new Map(entries.map((e) => [sourceKey(e.source), e]));
  const term = query.trim().toLowerCase();
  const matches = entries.filter(
    (e) =>
      (!project || e.scope === "global" || e.source.project === project) &&
      [e.name, e.source.file, scopeName(e), e.description].some((s) =>
        s?.toLowerCase().includes(term),
      ),
  );
  const runnable = matches.filter((e) => !e.isSubworkflow);
  const helpers = matches.filter((e) => e.isSubworkflow);
  const card = (entry: WorkflowCatalogEntry) => (
    <WorkflowCard
      key={sourceKey(entry.source)}
      entry={entry}
      bySource={bySource}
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
          className="btn"
          aria-pressed={showHelpers}
          onClick={() => setShowHelpers(!showHelpers)}
        >
          Subworkflows ({helpers.length})
        </button>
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
              Runnable Workflows{" "}
              <span className="count">{runnable.length}</span>
            </h2>
            {runnable.map(card)}
            {!runnable.length && (
              <div className="box empty">
                {term || project || helpers.length ? (
                  "No runnable workflows match this filter."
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
          {helpers.length > 0 &&
            (showHelpers ? (
              <section>
                <h2>
                  Reusable Subworkflows{" "}
                  <span className="count">{helpers.length}</span>
                </h2>
                {helpers.map(card)}
              </section>
            ) : (
              <button
                className="hidden-workflows"
                onClick={() => setShowHelpers(true)}
              >
                <ChevronRight /> {helpers.length} internal{" "}
                {helpers.length === 1 ? "subworkflow" : "subworkflows"} hidden
                (used inside parent workflows)
              </button>
            ))}
        </>
      )}
    </div>
  );
}
