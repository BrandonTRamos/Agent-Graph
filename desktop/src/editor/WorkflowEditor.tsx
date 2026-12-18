import reviewContract from "../../../service/src/run/review.contract.json";
import { Triggers } from "./Triggers";
import { agentStep } from "./Agent";
import { githubStep } from "./GitHub";
import { commandStep } from "./Command";
import { starter } from "./TypeScript";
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
  ["Flow", ["Loop", "Wait"]],
  ["Data & Scripts", ["TypeScript", "Data"]],
] as const;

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
  source,
  initial,
  selectedStep,
  disabled,
  onExit,
}: Props) {
  const [keyOnly, setKeyOnly] = useState(false);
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
  const [external, setExternal] = useState("");
  const [confirm, setConfirm] = useState<"close" | "reload">();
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
    const ids = new Set(allSteps(draft.steps).map((s) => s.id));
    const fresh = () => {
      let index = ids.size + 1;
      while (ids.has("step" + index)) index++;
      ids.add("step" + index);
      return "step" + index;
    };
    const id = fresh();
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
                  result: kind === "TypeScript" ? undefined : {},
                }),
      position: { x: 0, y: draft.steps.length * 120 },
    };
    if (kind === "TypeScript") {
      next.script = starter;
      next.profile = "readOnly";
      next.typescript = {
        inputSchema: { type: "object", properties: {} },
        inputs: {},
        timeoutSeconds: 300,
      };
    }
    if (kind === "Loop") {
      // A Loop holds its body inline; start it with one Data Step.
      const empty = { type: "object", properties: {} } as const;
      delete next.outputs;
      delete next.result;
      next.loop = {
        steps: [{ id: fresh(), name: "Data", outputs: empty, result: {} }],
      };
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
          disabled={disabled || dirty || !!external}
          title={dirty ? "Save before running" : "Enter Run inputs"}
          onClick={() => request("run")}
        >
          <Play />
          Test run
        </button>
        <button
          onClick={() =>
            dirty ? setConfirm("close") : onExit(saved, false, savedAny.current)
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
            <span>Discard unsaved changes?</span>
            <button onClick={() => setConfirm(undefined)}>Keep editing</button>
            {confirm === "close" ? (
              <button onClick={() => onExit(saved, false, savedAny.current)}>
                Discard and close
              </button>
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
          </>
        )}
      </div>
    </div>
  );
}
