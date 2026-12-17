import { useEffect, useState, type RefObject } from "react";
import { invoke } from "@tauri-apps/api/core";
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
import { invokeOperation } from "./service";
import { projectName, type Project, type useProjects } from "./Projects";
import type { EditorHandle } from "./WorkflowForm";
import type { Source, Workflow } from "./editor/definition";
import "./workflows.css";

interface WorkflowCatalogStep {
  id: string;
  name?: string;
  kind:
    | "agent"
    | "review"
    | "command"
    | "github"
    | "typescript"
    | "deployment"
    | "subworkflow"
    | "loop"
    | "parallel"
    | "wait"
    | "data";
  group?: string;
  internal: boolean;
  summary?: string;
  approval?: boolean;
  subworkflowFile?: string;
  subworkflowScope?: "global" | "project";
  loopMaxIterations?: number;
}
interface WorkflowCatalogEntry {
  source: { project?: string; file: string };
  scope: "global" | "project";
  projectId?: number;
  projectName?: string;
  name: string;
  description?: string;
  error?: string;
  isSubworkflow: boolean;
  usedBy: string[];
  subworkflows: {
    stepId: string;
    stepName?: string;
    file: string;
    scope: "global" | "project";
    isLoop: boolean;
  }[];
  stepCount: number;
  keyStepCount: number;
  steps: WorkflowCatalogStep[];
  inputCount: number;
  triggerCount: number;
  hasApprovals: boolean;
}
interface WorkflowCatalogResponse {
  workflows: WorkflowCatalogEntry[];
}

type Card = Pick<
  WorkflowCatalogEntry,
  | "source"
  | "scope"
  | "projectName"
  | "name"
  | "description"
  | "error"
  | "isSubworkflow"
  | "usedBy"
  | "subworkflows"
> & {
  steps: (Omit<WorkflowCatalogStep, "kind"> & {
    kind?: WorkflowCatalogStep["kind"];
  })[];
};

function sourceKey(source: Source) {
  return JSON.stringify([source.project, source.file]);
}

function childSource(parent: Card, call: Card["subworkflows"][number]): Source {
  return {
    file: call.file,
    project: call.scope === "project" ? parent.source.project : undefined,
  };
}

function scopeName(entry: Card) {
  return (
    entry.projectName ||
    (entry.source.project ? projectName(entry.source.project) : "Global")
  );
}

// Older services enumerate only project files. Resolve calls from their definitions
// so helpers stay hidden even when the catalog operation isn't installed yet.
async function projectWorkflow(project: Project, file: string): Promise<Card> {
  const source = { project: project.path, file };
  const card: Card = {
    source,
    scope: "project",
    name: file.replace(/\.workflow\.json$/, ""),
    steps: [],
    subworkflows: [],
    usedBy: [],
    isSubworkflow: false,
  };
  try {
    const { definition } = await invokeOperation<Workflow>("act", {
      operation: { op: "loadWorkflow", source },
    });
    card.name = definition.name;
    if (
      "description" in definition &&
      typeof definition.description === "string"
    )
      card.description = definition.description;
    for (const step of definition.steps) {
      card.steps.push({
        id: step.id,
        name: step.name,
        internal: "internal" in step && step.internal === true,
        approval: !!step.approval,
        kind: step.loop ? "loop" : undefined,
        loopMaxIterations: step.loop?.maxIterations,
      });
      if (step.subworkflow)
        card.subworkflows.push({
          stepId: step.id,
          stepName: step.name,
          file: step.subworkflow.file,
          scope: step.subworkflow.scope === "global" ? "global" : "project",
          isLoop: !!step.loop,
        });
    }
  } catch (e) {
    card.error = String(e);
  }
  return card;
}

async function catalog(
  signal: AbortSignal,
): Promise<{ entries: Card[]; fallback: boolean }> {
  try {
    const { workflows } = await invoke<WorkflowCatalogResponse>("act", {
      operation: { op: "listWorkflows" },
    });
    if (Array.isArray(workflows))
      return { entries: workflows, fallback: false };
  } catch {
    // Fall through to the project list on older desktop/service versions.
  }
  const { projects } = await invokeOperation<{ projects: Project[] }>("act", {
    operation: { op: "projects" },
  });
  const entries: Card[] = [];
  for (const project of projects) {
    for (const file of project.workflows ?? []) {
      if (signal.aborted) return { entries: [], fallback: true };
      entries.push(await projectWorkflow(project, file));
    }
  }
  const bySource = new Map(entries.map((e) => [sourceKey(e.source), e]));
  for (const parent of entries) {
    for (const call of parent.subworkflows) {
      const child = bySource.get(sourceKey(childSource(parent, call)));
      if (child) {
        child.isSubworkflow = true;
        if (!child.usedBy.includes(parent.name)) child.usedBy.push(parent.name);
      }
    }
  }
  return { entries, fallback: true };
}

function Pipeline({ steps }: { steps: Card["steps"] }) {
  const visible = steps.filter((s) => !s.internal);
  const internal = steps.length - visible.length;
  return (
    <div className="pipeline" aria-label="Workflow steps">
      {visible.map((step, i) => (
        <div key={step.id}>
          {i > 0 && <ChevronRight />}
          <span title={step.summary}>
            {step.name || step.id}
            {step.kind === "loop" && (
              <b title="Maximum passes">×{step.loopMaxIterations ?? 5}</b>
            )}
            {step.approval && <ShieldCheck aria-label="Approval required" />}
          </span>
        </div>
      ))}
      {internal > 0 && <small>+{internal} internal</small>}
    </div>
  );
}

type Actions = { editor: RefObject<EditorHandle | null>; disabled: boolean };

function WorkflowCard({
  entry,
  bySource,
  editor,
  disabled,
}: Actions & { entry: Card; bySource: Map<string, Card> }) {
  const { source, isSubworkflow, usedBy, steps, subworkflows } = entry;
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
      {subworkflows.length > 0 && (
        <div className="row workflow-links">
          Includes
          {subworkflows.map((call) => {
            const child = childSource(entry, call);
            const name =
              bySource.get(sourceKey(child))?.name ||
              call.stepName ||
              call.file;
            return (
              <button
                key={call.stepId}
                disabled={disabled}
                title={"Edit " + call.file}
                onClick={() => editor.current?.edit(child)}
              >
                {name}
              </button>
            );
          })}
        </div>
      )}
      {isSubworkflow && usedBy.length > 0 && (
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
  const [data, setData] = useState<Awaited<ReturnType<typeof catalog>>>();
  const [error, setError] = useState("");
  useEffect(() => {
    if (!connected) return;
    const controller = new AbortController();
    setError("");
    setData(undefined);
    catalog(controller.signal)
      .then((result) => {
        if (!controller.signal.aborted) setData(result);
      })
      .catch((e) => {
        if (!controller.signal.aborted) setError(String(e));
      });
    return () => controller.abort();
  }, [connected, registry.version]);

  const entries = data?.entries ?? [];
  const bySource = new Map(entries.map((e) => [sourceKey(e.source), e]));
  const term = query.trim().toLowerCase();
  const matches = entries.filter(
    (e) =>
      (!project || (e.source.project ?? "Local") === project) &&
      [e.name, e.source.file, scopeName(e), e.description].some((s) =>
        s?.toLowerCase().includes(term),
      ),
  );
  const runnable = matches.filter((e) => !e.isSubworkflow);
  const helpers = matches.filter((e) => e.isSubworkflow);
  const card = (entry: Card) => (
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
          Show subworkflows ({helpers.length})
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
      {error ? (
        <p role="alert">{error}</p>
      ) : !data ? (
        <p className="empty">
          {connected ? "Loading workflows…" : "Waiting for service…"}
        </p>
      ) : (
        <>
          {data.fallback && (
            <p className="catalog-note">
              Only project workflows are listed by this service. Use Open
              Workflow for global files.
            </p>
          )}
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
                    Create a global workflow or{" "}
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
