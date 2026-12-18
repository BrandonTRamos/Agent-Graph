import reviewContract from "../../../service/src/run/review.contract.json";
import { Triggers } from "./Triggers";
import { agentStep } from "./Agent";
import { githubStep } from "./GitHub";
import { commandStep } from "./Command";
import { starter } from "./TypeScript";
import { Fragment, useState, useEffect, useMemo, useRef } from "react";
import { invokeOperation as invoke } from "../service";
import {
  Play,
  Workflow as CanvasIcon,
  Undo2,
  Redo2,
  Braces,
  CheckCircle2,
  GitBranch,
  Save,
  X,
} from "lucide-react";
import { Returns } from "./Composition";
import { Inspector } from "./Inspector";
import { Fields, inputError } from "./Fields";
import { KindSymbol, libraryIcons } from "./symbols";
import { ReviewerInspector, newReviewer } from "./Reviewer";
import {
  allSteps,
  connect as connectSteps,
  findStep,
  insertAfter,
  removeStep,
  replaceStep,
} from "./definition";
import type { Definition, Step, Source, Workflow } from "./definition";
import { present, type Card } from "../canvas/presentation";
import { STEP_MIME, WorkflowPicture } from "../canvas/WorkflowPicture";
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
  const picture = useMemo(() => present(draft), [draft]);
  // A selection is a Step ID, a Loop ID from its tag, or one reviewer card.
  const reviewerMatch = /^(.+):reviewer:(\d+)$/.exec(selected);
  const reviewer = reviewerMatch ? Number(reviewerMatch[2]) : undefined;
  const step = findStep(
    draft.steps,
    reviewerMatch ? reviewerMatch[1] : selected,
  );
  const reviewers = Array.isArray(step?.review?.reviewers)
    ? (step.review.reviewers as unknown[])
    : undefined;
  // A route leaves a Step from the card its routes are drawn from, and
  // enters a Step at a card nothing inside the Step leads to.
  const inner = useMemo(() => {
    const stepOf = new Map(picture.cards.map((c) => [c.id, c.step]));
    const outs = new Set<string>();
    const ins = new Set<string>();
    for (const e of picture.edges)
      if (stepOf.get(e.from) === stepOf.get(e.to)) {
        outs.add(e.from);
        ins.add(e.to);
      }
    return { outs, ins };
  }, [picture]);
  function canStart(card: Card) {
    const source = findStep(draft.steps, card.step);
    return (
      card.role !== "start" &&
      !inner.outs.has(card.id) &&
      !!source &&
      !(source.next ?? []).some((r) => !r.when)
    );
  }
  function link(from: Card, to: Card) {
    if (!canStart(from) || to.role === "start" || inner.ins.has(to.id))
      return "Connect to the top of a Step at the same level.";
    return connectSteps(draft.steps, from.step, to.step, saved?.files);
  }
  function connect(from: Card, to: Card) {
    const steps = link(from, to);
    if (typeof steps === "string") return setError(steps);
    edit({ ...draft, steps });
    select(from.step, true);
  }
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
  function update(patch: Partial<Step>) {
    if (!step) return;
    edit({
      ...draft,
      steps: replaceStep(draft.steps, step.id, { ...step, ...patch }),
    });
  }
  function addReviewer() {
    if (!step?.review || !reviewers) return;
    update({
      review: {
        ...step.review,
        reviewers: [...reviewers, newReviewer(reviewers)],
      },
    });
    select(step.id + ":reviewer:" + reviewers.length);
  }
  // Add after the selected card, or after a card the Step was dropped on.
  function add(kind: string, after: string | undefined = step?.id) {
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
    // The start pill inserts before the first Step.
    const first = draft.steps[0];
    const steps =
      after === ""
        ? [
            { ...next, next: first ? [{ to: first.id }] : undefined },
            ...draft.steps,
          ]
        : after && findStep(draft.steps, after)
          ? insertAfter(draft.steps, after, next)
          : [...draft.steps, next];
    edit({ ...draft, steps });
    select(id);
  }
  function remove() {
    if (step?.review && reviewers && reviewer !== undefined) {
      update({
        review: {
          ...step.review,
          reviewers: reviewers.filter((_, i) => i !== reviewer),
        },
      });
      select(step.id);
      return;
    }
    if (!step) return;
    const steps = removeStep(draft.steps, step.id);
    if (typeof steps === "string") return setError(steps);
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
                {kinds.map((kind) => (
                  <button
                    key={kind}
                    draggable
                    onDragStart={(e) => {
                      e.dataTransfer.setData(STEP_MIME, kind);
                      e.dataTransfer.effectAllowed = "copy";
                    }}
                    onClick={() => add(kind)}
                  >
                    <KindSymbol kind={libraryIcons[kind]} />
                    {kind}
                  </button>
                ))}
              </Fragment>
            ))}
            {reviewers && reviewers.length < 3 && (
              <>
                <small>In parallel</small>
                <button onClick={addReviewer}>
                  <KindSymbol kind="parallel" />
                  Another reviewer
                </button>
              </>
            )}
            <small>Settings</small>
            <button onClick={() => select("")}>
              <span className="cv-icon ed-settings-icon">
                <GitBranch />
              </span>
              Workflow
            </button>
          </div>
          <div className="ed-canvas">
            <WorkflowPicture
              picture={picture}
              editable
              selected={step ? selected : undefined}
              onSelectCard={(card) =>
                select(card.role === "reviewer" ? card.id : card.step)
              }
              onSelectTag={(loop) => select(loop)}
              onSelectEdge={(edge) =>
                // A Loop's limit fallback is set up on the Loop itself.
                edge.step && select(edge.step, edge.kind !== "limit")
              }
              onClear={() => select("")}
              onConnect={connect}
              canStart={canStart}
              canLink={(from, to) => typeof link(from, to) !== "string"}
              onDropStep={(kind, after) =>
                add(kind, after ? after.step : undefined)
              }
            >
              <div className="cv-tools ed-tools">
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
              </div>
            </WorkflowPicture>
          </div>
          <div className="ed-inspector" key={generation + ":" + selected}>
            {step?.review && reviewers && reviewer !== undefined ? (
              <ReviewerInspector
                key={step.id + reviewer + generation}
                step={step}
                index={reviewer}
                update={update}
              />
            ) : step ? (
              <Inspector
                selectReviewer={(i) => select(step.id + ":reviewer:" + i)}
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
            · {count(allSteps(draft.steps).length)}
          </>
        )}
      </div>
    </div>
  );
}

function count(steps: number) {
  return steps === 1 ? "1 Step" : `${steps} Steps`;
}
