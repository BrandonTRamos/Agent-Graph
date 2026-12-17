import type { Activity, TriggerActivity } from "./service";
import { createPortal } from "react-dom";
import { useImperativeHandle, type Ref } from "react";
import { WorkflowAccess } from "./Access";
import { lazy, Suspense, useRef, useState } from "react";
import { invokeOperation as invoke } from "./service";
import { FolderOpen, Play } from "lucide-react";
import "./workflow.css";

import type { Field, Source, Workflow } from "./editor/definition";
const WorkflowEditor = lazy(() => import("./editor/WorkflowEditor"));

function control(name: string, field: Field, required: boolean) {
  const options =
    field.enum ?? (field.type === "boolean" ? [true, false] : undefined);
  const initial =
    field.default === undefined ? "" : JSON.stringify(field.default);
  if (options)
    return (
      <select name={name} required={required} defaultValue={initial}>
        <option value="">Select…</option>
        {options.map((option) => (
          <option key={JSON.stringify(option)} value={JSON.stringify(option)}>
            {typeof option === "string" ? option : JSON.stringify(option)}
          </option>
        ))}
      </select>
    );
  if (field.type === "array" || field.type === "object")
    return (
      <textarea
        name={name}
        required={required}
        defaultValue={initial}
        placeholder={field.type === "array" ? '["item"]' : '{"key": "value"}'}
      />
    );
  const numeric = field.type !== "string";
  return (
    <input
      name={name}
      required={required}
      type={numeric ? "number" : "text"}
      defaultValue={String(field.default ?? "")}
      min={field.minimum}
      max={field.maximum}
      step={field.type === "integer" ? 1 : "any"}
    />
  );
}

function parse(form: HTMLFormElement, fields: Record<string, Field>) {
  const data = new FormData(form);
  const inputs: Record<string, unknown> = Object.create(null);
  for (const [key, field] of Object.entries(fields)) {
    const raw = String(data.get(key) ?? "");
    if (!raw) continue;
    try {
      inputs[key] =
        field.type === "string" && !field.enum ? raw : JSON.parse(raw);
    } catch {
      throw new Error(key + " must be valid JSON");
    }
  }
  return inputs;
}

export interface EditorHandle {
  edit: (source: Source, step?: string) => void;
}
export function WorkflowForm({
  ref,
  events,
  suspended,
  disabled,
  onStart,
}: {
  events: Activity[];
  ref?: Ref<EditorHandle>;
  suspended?: boolean;
  disabled: boolean;
  onStart: (id: number) => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [workflow, setWorkflow] = useState<Workflow>();
  const [saved, setSaved] = useState<Source[]>([]);
  async function open() {
    dialog.current?.showModal();
    setSaved([]);
    try {
      const { projects } = await invoke<{
        projects: { path: string; workflows?: string[] }[];
      }>("act", { operation: { op: "projects" } });
      setSaved(
        projects.flatMap(({ path, workflows }) =>
          (workflows ?? []).map((file) => ({ project: path, file })),
        ),
      );
    } catch {
      // Manual paths remain available when the project list is unavailable.
    }
  }
  async function load(selected: Source) {
    setError("");
    setBusy(true);
    try {
      const loaded = await invoke<Workflow>("act", {
        operation: { op: "loadWorkflow", source: selected },
      });
      setSource(selected);
      setProjectScope(!!selected.project);
      setWorkflow(loaded);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  const [projectScope, setProjectScope] = useState(false);
  const [source, setSource] = useState<Source>();
  const [managing, setManaging] = useState(false);
  const [editing, setEditing] = useState(false);
  const [session, reset] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [fromRun, returnToRun] = useState<{ step?: string }>();
  useImperativeHandle(ref, () => ({
    async edit(source, step) {
      if (busy || disabled) return;
      setBusy(true);
      setManaging(false);
      setError("");
      setSource(source);
      setTrigger("");
      showHistory(false);
      setWorkflow(undefined);
      setProjectScope(!!source.project);
      dialog.current?.showModal();
      try {
        setWorkflow(
          await invoke<Workflow>("act", {
            operation: { op: "loadWorkflow", source },
          }),
        );
        returnToRun({ step });
        setEditing(true);
      } catch (e) {
        setError(String(e));
      } finally {
        setBusy(false);
      }
    },
  }));
  const schema = workflow?.definition.inputs;
  const [trigger, setTrigger] = useState("");
  const [history, showHistory] = useState(false);
  const manual = workflow?.definition.triggers?.filter(
    (r) => r.kind === "manual",
  );
  const activity = events
    .filter(
      (e) =>
        e.request &&
        e.request.source.file === source?.file &&
        (e.request.source.project ?? "") === (source?.project ?? ""),
    )
    .slice(-100)
    .reverse();
  async function submit(
    form: HTMLFormElement,
    action: string | null | undefined,
  ) {
    setBusy(true);
    setError("");
    try {
      if (workflow && schema) {
        const operation = {
          op: "startWorkflow" as const,
          mode: String(new FormData(form).get("workspace-mode") ?? "isolated"),
          branch:
            String(new FormData(form).get("workspace-branch") ?? "") ||
            undefined,
          retentionDays: new FormData(form).get("workspace-days")
            ? Number(new FormData(form).get("workspace-days"))
            : undefined,
          source: source!,
          revision: workflow.revision,
          trigger: trigger || undefined,
          inputs: trigger
            ? JSON.parse(String(new FormData(form).get("event")))
            : parse(form, schema.properties),
        };
        const { run, request } = await invoke<{
          run?: { id: number };
          request: TriggerActivity;
        }>("act", {
          operation,
        });
        if (!run) {
          setError(request.status + " · " + request.reason);
          return;
        }
        dialog.current?.close();
        onStart(run.id);
      } else {
        const data = new FormData(form);
        const source = {
          file: String(data.get("file")),
          project: projectScope ? String(data.get("project")) : undefined,
        };
        if (action === "access") {
          setSource(source);
          setManaging(true);
          return;
        }
        setManaging(false);
        if (action === "new") {
          setSource(source);
          setEditing(true);
          return;
        }
        await load(source);
      }
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  if (suspended) return null;
  return (
    <>
      <button className="btn" disabled={disabled} onClick={() => void open()}>
        <FolderOpen />
        Open Workflow
      </button>
      {createPortal(
        <dialog
          className={editing ? "editor" : "workflow"}
          ref={dialog}
          onClose={() => reset((n) => n + 1)}
          aria-labelledby="workflow-title"
          onCancel={(e) => {
            if (busy || editing) e.preventDefault();
          }}
        >
          {editing && source ? (
            <Suspense fallback="Opening editor…">
              <WorkflowEditor
                source={source}
                initial={workflow}
                disabled={disabled}
                selectedStep={fromRun?.step}
                onExit={(saved, test) => {
                  if (fromRun && !test) dialog.current?.close();
                  returnToRun(undefined);
                  setWorkflow(saved);
                  setTrigger("");
                  setEditing(false);
                  setError("");
                }}
              />
            </Suspense>
          ) : (
            <>
              <div className="row">
                <h1 id="workflow-title">
                  {workflow?.definition.name ?? "Open Workflow"}
                </h1>
                <button
                  className="btn"
                  disabled={busy}
                  onClick={() => dialog.current?.close()}
                >
                  Close
                </button>
              </div>
              <form
                key={workflow?.revision ?? "source"}
                onChange={() => setManaging(false)}
                onSubmit={(e) => {
                  e.preventDefault();
                  void submit(
                    e.currentTarget,
                    (e.nativeEvent as SubmitEvent).submitter?.getAttribute(
                      "value",
                    ),
                  );
                }}
              >
                <fieldset disabled={busy}>
                  {schema ? (
                    <>
                      <small>
                        {source?.project ?? "Global"} · {source?.file}
                      </small>
                      {!!manual?.length && (
                        <label>
                          Manual Trigger
                          <select
                            value={trigger}
                            onChange={(e) => setTrigger(e.target.value)}
                          >
                            <option value="">Direct inputs</option>
                            {manual.map((r) => (
                              <option key={r.id}>{r.id}</option>
                            ))}
                          </select>
                        </label>
                      )}
                      {trigger ? (
                        <label>
                          Event data · JSON
                          <textarea name="event" defaultValue="{}" />
                        </label>
                      ) : (
                        Object.entries(schema.properties).map(
                          ([name, field]) => {
                            const required =
                              schema.required?.includes(name) ?? false;
                            return (
                              <label key={name}>
                                <span>
                                  {field.title ?? name}
                                  {required ? " *" : ""} · {field.type}
                                </span>
                                {control(name, field, required)}
                                {field.description && (
                                  <small>{field.description}</small>
                                )}
                              </label>
                            );
                          },
                        )
                      )}
                    </>
                  ) : (
                    <>
                      {saved.length > 0 && (
                        <label>
                          Saved project workflows
                          <select
                            value=""
                            onChange={(e) => {
                              if (e.target.value)
                                void load(saved[Number(e.target.value)]);
                            }}
                          >
                            <option value="">Choose a workflow…</option>
                            {saved.map(({ project, file }, index) => (
                              <option key={index} value={index}>
                                {project?.split("/").pop()} · {file}
                              </option>
                            ))}
                          </select>
                        </label>
                      )}
                      <label>
                        Scope
                        <select
                          value={projectScope ? "project" : "global"}
                          onChange={(e) =>
                            setProjectScope(e.target.value === "project")
                          }
                        >
                          <option value="global">Global</option>
                          <option value="project">Project</option>
                        </select>
                      </label>
                      {projectScope && (
                        <label>
                          Repository directory
                          <input
                            required
                            name="project"
                            defaultValue={source?.project}
                            placeholder="/home/me/project"
                          />
                        </label>
                      )}
                      <label>
                        Workflow file
                        <input
                          required
                          name="file"
                          defaultValue={source?.file}
                          placeholder="review.workflow.json"
                        />
                      </label>
                      <small>
                        {projectScope
                          ? "From .agent-graph/workflows in the repository"
                          : "From agent-graph/workflows in your configuration directory"}
                      </small>
                    </>
                  )}
                  {workflow &&
                    source?.project &&
                    schema?.properties.repository &&
                    schema.properties.base &&
                    schema.properties.target && (
                      <button
                        type="button"
                        className="btn"
                        onClick={async (e) => {
                          const form = e.currentTarget.form!;
                          try {
                            const { projects } = await invoke<{
                              projects: {
                                id: number;
                                path: string;
                                head: string;
                                branch: string;
                              }[];
                            }>("act", { operation: { op: "projects" } });
                            const project = projects.find(
                              (p) => p.path === source.project,
                            );
                            if (!project?.head || !project.branch)
                              throw Error(
                                "Register a Project with a checked-out branch first",
                              );
                            const fill = (key: string, value: string) => {
                              const input = form.elements.namedItem(key);
                              if (input instanceof HTMLInputElement)
                                input.value = value;
                            };
                            fill("base", project.head);
                            fill("target", project.branch);
                            fill(
                              "branch",
                              "agent-graph/" + crypto.randomUUID(),
                            );
                            const { repositories } = await invoke<{
                              repositories: { repository: string }[];
                            }>("act", {
                              operation: {
                                op: "githubReadiness",
                                project: project.id,
                              },
                            });
                            if (repositories.length !== 1)
                              throw Error(
                                "Choose a granted repository in Projects and enter its name here",
                              );
                            fill("repository", repositories[0].repository);
                            setError("");
                          } catch (e) {
                            setError(String(e));
                          }
                        }}
                      >
                        Fill from Project
                      </button>
                    )}
                  {workflow && source?.project && (
                    <fieldset>
                      <legend>Workspace</legend>
                      <label>
                        Checkout
                        <select name="workspace-mode">
                          <option value="isolated">Generated branch</option>
                          <option value="existing">
                            Existing branch in a private copy
                          </option>
                          <option value="current">
                            Current checkout (read-only)
                          </option>
                        </select>
                      </label>
                      <label>
                        Local branch (leave blank for current)
                        <input name="workspace-branch" />
                      </label>
                      <label>
                        Retention days
                        <input
                          type="number"
                          name="workspace-days"
                          placeholder="7"
                          min="0"
                          max="65535"
                        />
                      </label>
                    </fieldset>
                  )}
                  {workflow && (
                    <button
                      type="button"
                      className="btn"
                      onClick={() => setEditing(true)}
                    >
                      Edit Workflow
                    </button>
                  )}
                  {error && <p role="alert">{error}</p>}
                  <div className="row">
                    {workflow && (
                      <button
                        className="btn"
                        type="button"
                        onClick={() => {
                          setWorkflow(undefined);
                          setTrigger("");
                          showHistory(false);
                          setError("");
                        }}
                      >
                        Change Workflow
                      </button>
                    )}
                    <button className="btn primary" disabled={disabled}>
                      {workflow ? (
                        <>
                          <Play />
                          Start Workflow
                        </>
                      ) : (
                        "Load Workflow"
                      )}
                    </button>
                    {!workflow && (
                      <button className="btn" value="new" disabled={disabled}>
                        New Workflow
                      </button>
                    )}
                  </div>
                  {!workflow && (
                    <button className="btn" value="access" disabled={disabled}>
                      Manage access
                    </button>
                  )}
                </fieldset>
              </form>
              {workflow &&
              (workflow.definition.triggers?.length ||
                workflow.definition.overlap ||
                activity.length) ? (
                <fieldset>
                  <button
                    className="btn"
                    aria-expanded={history}
                    onClick={() => showHistory(!history)}
                  >
                    Trigger activity
                  </button>
                  {history &&
                    (!activity.length ? (
                      <small>No requests yet</small>
                    ) : (
                      activity.map((e) => {
                        const r = e.request!;
                        return (
                          <div key={e.seq}>
                            <small>
                              {new Date(e.at).toLocaleString()} · {r.sourceKind}{" "}
                              {r.trigger} {r.id && "#" + r.id}
                            </small>
                            <div>
                              {r.status} · {r.reason}
                            </div>
                            {r.runId && (
                              <button
                                className="btn"
                                onClick={() => {
                                  dialog.current?.close();
                                  onStart(r.runId!);
                                }}
                              >
                                Run #{r.runId}
                              </button>
                            )}
                          </div>
                        );
                      })
                    ))}
                </fieldset>
              ) : null}
              {managing && (
                <small>
                  Creating a Workflow resets prior grants. Grant authoring again
                  after creation to allow edits.
                </small>
              )}
              {(workflow || managing) && source && (
                <WorkflowAccess
                  workflow={workflow}
                  key={session + (managing ? "-source" : "-loaded")}
                  source={source}
                  disabled={disabled || busy}
                />
              )}
            </>
          )}
        </dialog>,
        document.body,
      )}
    </>
  );
}
