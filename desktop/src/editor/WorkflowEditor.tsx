import reviewContract from "../../../service/src/run/review.contract.json";
import { Triggers } from "./Triggers";
import { agentStep } from "./Agent";
import { githubStep } from "./GitHub";
import { commandStep } from "./Command";
import { Fragment, useState, useEffect, useRef } from "react";
import { invokeOperation as invoke } from "../service";
import {
  Play,
  Workflow as CanvasIcon,
  Undo2,
  Redo2,
  Network,
  Braces,
  CheckCircle2,
  GitBranch,
  Save,
  ArrowLeft,
  X,
} from "lucide-react";
import { Returns } from "./Composition";
import { Inspector } from "./Inspector";
import { Fields, inputError } from "./Fields";
import { Graph, stepIcons, StepSymbol } from "./Graph";
import { allSteps, arrange, isInternalStep, stepSubtitle } from "./definition";
import type { Definition, Step, Source, Workflow } from "./definition";
import "./editor.css";

interface Props {
  source: Source;
  initial?: Workflow;
  disabled: boolean;
  selectedStep?: string;
  onExit: (saved?: Workflow, test?: boolean, changed?: boolean) => void;
}

const library = [
  ["Core steps", ["Agent", "Command", "GitHub", "Review"]],
  ["Flow & Reuse", ["Loop", "Subworkflow", "Wait"]],
  ["Data & Scripts", ["TypeScript", "Data"]],
] as const;

interface EditorContext {
  source: Source;
  saved?: Workflow;
  draft: Definition;
  selected: string;
  past: Definition[];
  future: Definition[];
  keyOnly: boolean;
}

function reviewStep(): Pick<Step, "review" | "profile" | "outputs"> {
  return {
    profile: "readOnly",
    review: {
      repository: "",
      base: "",
      head: "",
      strategy: "specialized",
      reviewers: [],
    },
    // Validation requires the exact service contract, including constraints.
    outputs: structuredClone(reviewContract.outputs) as Step["outputs"],
  };
}

export default function WorkflowEditor({
  source: rootSource,
  initial,
  selectedStep,
  disabled,
  onExit,
}: Props) {
  const [source, setSource] = useState(rootSource);
  const [navStack, setNavStack] = useState<EditorContext[]>([]);
  const [keyOnly, setKeyOnly] = useState(false);
  const parent = navStack.at(-1);
  const [saved, setSaved] = useState(initial);
  const savedAny = useRef(false);
  const [draft, setDraft] = useState<Definition>(
    initial?.definition ?? {
      name: source.file.replace(/\.workflow\.json$/, ""),
      version: 1,
      inputs: { type: "object", properties: {} },
      steps: [],
    },
  );
  const [json, setJson] = useState(false);
  const [generation, refresh] = useState(0);
  const past = useRef<Definition[]>([]);
  const future = useRef<Definition[]>([]);
  const dragging = useRef(false);
  const [selected, setSelected] = useState(selectedStep ?? "");
  const [routing, setRouting] = useState(false);
  function select(id: string, routes = false) {
    setSelected(id);
    setRouting(routes);
  }
  function connect(source: string, target: string) {
    const steps = draft.steps.map((s) =>
      s.id === source ? { ...s, next: [...(s.next ?? []), { to: target }] } : s,
    );
    edit({ ...draft, steps });
    select(source, true);
  }
  const step = draft.steps.find((s) => s.id === selected);
  const [valid, setValid] = useState(!!initial);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const dirty = saved?.definition !== draft;
  const rootSaved = navStack.length ? navStack[0].saved : saved;
  const parentDirty = navStack.some(
    (context) => context.saved?.definition !== context.draft,
  );
  const [external, setExternal] = useState("");
  const [confirm, setConfirm] = useState<"close" | "reload" | "back">();
  function showWorkflow(context: EditorContext) {
    setSource(context.source);
    setSaved(context.saved);
    replace(context.draft);
    select(context.selected);
    past.current = context.past;
    future.current = context.future;
    setKeyOnly(context.keyOnly);
    setJson(false);
    setExternal("");
    setValid(context.saved?.definition === context.draft);
    refresh((g) => g + 1);
  }

  async function openSubworkflow(step: Step) {
    const call = step.subworkflow;
    if (!call?.file || disabled || busy) return;
    const child = {
      file: call.file,
      project: call.scope === "project" ? source.project : undefined,
    };
    if (call.scope === "project" && !child.project)
      return setError("Choose a project before opening a project workflow.");
    if (
      [source, ...navStack.map((c) => c.source)].some(
        (s) => s.file === child.file && s.project === child.project,
      )
    )
      return setError("This workflow is already open in the current path.");
    setBusy(true);
    try {
      const workflow = await load(child);
      // A parent draft stays in memory, including its independent undo history.
      setNavStack([
        ...navStack,
        {
          source,
          saved,
          draft,
          selected,
          past: past.current,
          future: future.current,
          keyOnly,
        },
      ]);
      showWorkflow({
        source: child,
        saved: workflow,
        draft: workflow.definition,
        selected: "",
        past: [],
        future: [],
        keyOnly: false,
      });
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  function back(discard = false) {
    if (!parent) return;
    if (dirty && !discard) return setConfirm("back");
    setNavStack(navStack.slice(0, -1));
    showWorkflow(parent);
  }
  function load(source: Source) {
    return invoke<Workflow>("act", {
      operation: { op: "loadWorkflow", source },
    });
  }
  useEffect(() => {
    if (!saved || disabled || busy) return;
    let stopped = false;
    let timer: number;
    async function check() {
      try {
        const disk = await load(source);
        if (!stopped)
          setExternal(
            disk.revision !== saved!.revision ||
              JSON.stringify(disk.files) !== JSON.stringify(saved!.files)
              ? "Changed on disk"
              : "",
          );
      } catch (e) {
        if (!stopped) setExternal("Cannot check disk · " + String(e));
      }
      if (!stopped) timer = window.setTimeout(check, 3000);
    }
    void check();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [saved, source, disabled, busy]);
  function replace(next: Definition) {
    dragging.current = false;
    setConfirm(undefined);
    setError("");
    setValid(false);
    setDraft(next);
  }
  function edit(next: Definition, moving = false) {
    if (!dragging.current) {
      past.current.push(draft);
      if (past.current.length > 100) past.current.shift();
    }
    future.current = [];
    replace(next);
    dragging.current = moving;
  }
  function restore(redo = false) {
    const previous = (redo ? future : past).current.pop();
    if (!previous) return;
    (redo ? past : future).current.push(draft);
    replace(previous);
    refresh((g) => g + 1);
  }
  function tidy() {
    const positions = arrange(draft.steps);
    edit({
      ...draft,
      steps: draft.steps.map((s) => ({
        ...s,
        position: { ...s.position, ...positions.get(s.id) },
      })),
    });
    refresh((g) => g + 1);
  }
  function update(patch: Partial<Step>) {
    if (keyOnly && step && isInternalStep({ ...step, ...patch }))
      setKeyOnly(false);
    edit({
      ...draft,
      steps: draft.steps.map((s) => (s === step ? { ...s, ...patch } : s)),
    });
  }
  function add(kind: (typeof library)[number][1][number]) {
    setKeyOnly(false);
    const call = kind === "Loop" || kind === "Subworkflow";
    let index = draft.steps.length + 1;
    while (allSteps(draft.steps).some((s) => s.id === "step" + index)) index++;
    const id = "step" + index;
    const next: Step = {
      id,
      name: kind,
      ...(kind === "Wait" ? { waitSeconds: 1 } : {}),
      ...(kind === "Agent"
        ? agentStep()
        : kind === "Review"
          ? reviewStep()
          : kind === "GitHub"
            ? githubStep()
            : kind === "Command"
              ? commandStep()
              : {
                  outputs: { type: "object", properties: {} },
                  result: call || kind === "TypeScript" ? undefined : {},
                }),
      position: { x: 0, y: draft.steps.length * 120 },
    };
    if (kind === "TypeScript") {
      next.scriptFile = "";
      next.profile = "readOnly";
      next.typescript = {
        inputSchema: { type: "object", properties: {} },
        inputs: {},
        timeoutSeconds: 300,
      };
    }
    if (call) {
      next.subworkflow = { file: "", scope: "global", inputs: {} };
      if (kind === "Loop")
        next.loop = { until: { ref: "loop.index", equals: 5 } };
    }
    const steps = draft.steps.map((s) =>
      s === step && !s.next?.length ? { ...s, next: [{ to: id }] } : s,
    );
    edit({ ...draft, steps: [...steps, next] });
    select(id);
  }
  function remove() {
    const steps = draft.steps
      .filter((s) => s !== step)
      .map((s) => {
        const next = { ...s };
        if (s.next) next.next = s.next.filter((edge) => edge.to !== selected);
        if (s.recovery) {
          next.recovery = { ...s.recovery };
          for (const [category, rule] of Object.entries(s.recovery)) {
            if (rule.fallback !== selected) continue;
            const { fallback, ...rest } = rule;
            if (Object.keys(rest).length) next.recovery[category] = rest;
            else delete next.recovery[category];
          }
          if (!Object.keys(next.recovery).length) delete next.recovery;
        }
        if (s.loop?.fallback === selected) {
          next.loop = { ...s.loop };
          delete next.loop.fallback;
          if (next.loop.onLimit === "fallback") next.loop.onLimit = "pause";
        }
        return next;
      });
    edit({ ...draft, steps });
    select("");
  }
  async function request(action: "save" | "reload" | "validate" | "run") {
    if (action === "reload" && dirty && confirm !== "reload")
      return setConfirm("reload");
    setConfirm(undefined);
    setBusy(true);
    try {
      if (action !== "reload") {
        if (!draft.steps.length)
          throw "Add a Step before validating the graph.";
        for (const s of draft.steps) {
          const problem = inputError(s);
          if (problem) throw problem;
        }
      }
      if (action === "validate" || action === "run") {
        await invoke("act", {
          operation: { op: "validateWorkflow", source, definition: draft },
        });
        setValid(true);
        setError("");
        if (action === "run" && saved) onExit(saved, true, savedAny.current);
        return;
      }
      const result =
        action === "reload"
          ? await load(source)
          : await invoke<Workflow>("act", {
              operation: {
                op: "saveWorkflow",
                source,
                definition: draft,
                revision: saved?.revision,
              },
            });
      setExternal("");
      if (action === "save") savedAny.current = true;
      setSaved(result);
      if (action === "reload") {
        past.current = [];
        future.current = [];
        refresh((g) => g + 1);
      }
      replace(result.definition);
      setValid(true);
    } catch (e) {
      setValid(false);
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <div
      className="ed-frame"
      inert={busy}
      onKeyDown={(e) => {
        if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") {
          e.preventDefault();
          if (!disabled) void request("save");
        }
        if (
          (e.ctrlKey || e.metaKey) &&
          e.key.toLowerCase() === "z" &&
          !(e.target as HTMLElement).closest("input,textarea,select")
        ) {
          e.preventDefault();
          restore(e.shiftKey);
        }
      }}
    >
      <div className="ed-head">
        <div>
          <small>
            <GitBranch /> {source.project ?? "Global"} / {source.file}
          </small>
          <div className="ed-crumbs">
            {parent && (
              <>
                <button
                  onClick={() => back()}
                  title={"Back to " + parent.source.file}
                >
                  <ArrowLeft />
                  <span>
                    {parent.draft.name || parent.source.file}
                    {parent.saved?.definition !== parent.draft && " *"}
                  </span>
                </button>{" "}
                /
              </>
            )}
            <h1 id="workflow-title">{draft.name || "Untitled Workflow"}</h1>
          </div>
        </div>
        <div className="ed-switch">
          <button aria-pressed={!json} onClick={() => setJson(false)}>
            <CanvasIcon />
            Canvas
          </button>
          <button aria-pressed={json} onClick={() => setJson(true)}>
            <Braces />
            JSON
          </button>
        </div>
        <button disabled={disabled} onClick={() => request("validate")}>
          Validate
        </button>
        {saved && (
          <button disabled={disabled} onClick={() => request("reload")}>
            Reload
          </button>
        )}
        <button disabled={disabled} onClick={() => request("save")}>
          <Save />
          Save
        </button>
        <button
          className="btn primary"
          disabled={disabled || dirty || !!external || !!parent}
          title={
            parent
              ? "Return to the top-level workflow to test run"
              : dirty
                ? "Save before running"
                : "Enter Run inputs"
          }
          onClick={() => request("run")}
        >
          <Play />
          Test run
        </button>
        <button
          onClick={() =>
            dirty || parentDirty
              ? setConfirm("close")
              : onExit(rootSaved, false, savedAny.current)
          }
          aria-label="Close editor"
        >
          <X />
        </button>
      </div>
      {json ? (
        <pre className="ed-source">{JSON.stringify(draft, null, 2)}</pre>
      ) : (
        <div className="ed-body">
          <div className="ed-library">
            <b>Add step</b>
            {step && (
              <span className="ed-after">After {step.name || step.id}</span>
            )}
            {library.map(([heading, kinds]) => (
              <Fragment key={heading}>
                <small>{heading}</small>
                {kinds.map((kind) => {
                  const Icon = stepIcons[kind];
                  return (
                    <button key={kind} onClick={() => add(kind)}>
                      <Icon />
                      {kind}
                    </button>
                  );
                })}
              </Fragment>
            ))}
            <small>Settings</small>
            <button onClick={() => select("")}>
              <GitBranch />
              Workflow
            </button>
          </div>
          <div className="ed-canvas">
            <Graph
              key={generation + ":" + draft.steps.length + ":" + keyOnly}
              keyOnly={keyOnly}
              onOpenSubworkflow={openSubworkflow}
              edit={edit}
              draft={draft}
              selected={selected}
              select={select}
              connect={connect}
            />
            <div className="ed-tools">
              <button
                className="ed-focus"
                aria-pressed={keyOnly}
                onClick={() => {
                  if (step && isInternalStep(step)) select("");
                  setKeyOnly(true);
                }}
              >
                Key steps
              </button>
              <button
                className="ed-focus"
                aria-pressed={!keyOnly}
                onClick={() => setKeyOnly(false)}
              >
                All steps
              </button>
              <button
                aria-label="Undo"
                title="Undo"
                disabled={!past.current.length}
                onClick={() => restore()}
              >
                <Undo2 />
              </button>
              <button
                aria-label="Redo"
                title="Redo"
                disabled={!future.current.length}
                onClick={() => restore(true)}
              >
                <Redo2 />
              </button>
              <button
                aria-label="Arrange Steps"
                title="Arrange Steps"
                disabled={!draft.steps.length}
                onClick={tidy}
              >
                <Network />
              </button>
            </div>
          </div>
          <div className="ed-inspector" key={generation + ":" + selected}>
            {step ? (
              <Inspector
                source={source}
                onOpenSubworkflow={openSubworkflow}
                promptSaved={(text) => {
                  const file = step.promptFile;
                  if (saved && file)
                    setSaved((current) =>
                      current === saved
                        ? {
                            ...saved,
                            files: { ...saved.files, [file]: text },
                          }
                        : current,
                    );
                }}
                routing={routing}
                key={step.id + saved?.revision + routing + generation}
                draft={draft}
                step={step}
                update={update}
                files={saved?.files ?? {}}
                error={error}
                remove={remove}
              />
            ) : (
              <>
                <label>
                  Workflow name
                  <input
                    name="workflowName"
                    value={draft.name}
                    onChange={(e) => edit({ ...draft, name: e.target.value })}
                  />
                </label>
                <label>
                  Description
                  <textarea
                    name="workflowDescription"
                    rows={3}
                    value={draft.description ?? ""}
                    onChange={(e) =>
                      edit({
                        ...draft,
                        description: e.target.value || undefined,
                      })
                    }
                  />
                </label>
                <b>Pipeline overview</b>
                <div className="ed-overview">
                  {draft.steps.every(isInternalStep) && (
                    <small>No key steps yet.</small>
                  )}
                  {draft.steps
                    .filter((s) => !isInternalStep(s))
                    .map((s) => (
                      <button key={s.id} onClick={() => select(s.id)}>
                        <StepSymbol step={s} />
                        <span>
                          <b>{s.name || s.id}</b>
                          <small>{stepSubtitle(s)}</small>
                        </span>
                      </button>
                    ))}
                </div>
                <b>Workflow inputs</b>
                <Fields
                  schema={draft.inputs}
                  kind="input"
                  change={(inputs) => edit({ ...draft, inputs })}
                />
                <div className="ed-section">
                  <Returns draft={draft} edit={edit} />
                </div>
                <div className="ed-section">
                  <Triggers
                    key={
                      generation +
                      ":" +
                      draft.triggers?.length +
                      ":" +
                      saved?.revision
                    }
                    draft={draft}
                    edit={edit}
                  />
                </div>
              </>
            )}
          </div>
        </div>
      )}
      <div className="ed-foot">
        {confirm ? (
          <>
            <span>
              {confirm === "close" && parentDirty
                ? "Discard unsaved changes in all open workflows?"
                : "Discard unsaved changes?"}
            </span>
            <button onClick={() => setConfirm(undefined)}>Keep editing</button>
            {confirm === "close" ? (
              <button
                onClick={() => onExit(rootSaved, false, savedAny.current)}
              >
                Discard and close
              </button>
            ) : confirm === "back" ? (
              <button onClick={() => back(true)}>Discard and go back</button>
            ) : (
              <button onClick={() => request("reload")}>
                Discard and reload
              </button>
            )}
          </>
        ) : (
          <>
            {valid && <>Graph valid · </>}
            {external && <span role="alert">{external}</span>}
            {error ? (
              <span role="alert">{error}</span>
            ) : dirty ? (
              "Unsaved changes"
            ) : (
              <>
                <CheckCircle2 /> Saved
              </>
            )}{" "}
            · {draft.steps.length} Steps
            {parentDirty && " · Unsaved parent changes"}
          </>
        )}
      </div>
    </div>
  );
}
