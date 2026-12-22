import reviewContract from "../../../service/src/run/review.contract.json";
import { Triggers } from "./Triggers";
import { agentStep } from "./Agent";
import { githubStep } from "./GitHub";
import { commandStep } from "./Command";
import { starter } from "./TypeScript";
import { Fragment, useState, useEffect, useMemo, useRef } from "react";
import { invokeOperation } from "../service";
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
  Plus,
  RotateCw,
  ShieldCheck,
} from "lucide-react";
import { Returns } from "./Composition";
import { Inspector } from "./Inspector";
import { Fields, inputError, pathVariables } from "./Fields";
import { KindSymbol, libraryIcons } from "./symbols";
import { ReviewerInspector } from "./Reviewer";
import { fitReviewers, reviewerCount } from "./reviewers";
import {
  addToLane,
  allSteps,
  changeLane,
  connect as connectSteps,
  findStep,
  insertAfter,
  laneOf,
  removeFromLane,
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

const pathKinds: string[] = ["Agent", "Wait", "Data"];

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
      reviewers: fitReviewers([], "specialized"),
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
  const [selected, setSelected] = useState(selectedStep ?? "");
  const [routing, setRouting] = useState(false);
  // On a narrow window the library opens from "+ Add step".
  const [adding, setAdding] = useState(false);
  function select(id: string, routes = false) {
    setSelected(id);
    setRouting(routes);
  }
  const picture = useMemo(() => present(draft), [draft]);
  // A selection is a Step ID, a Loop ID from its tag, one reviewer card or
  // one path card of a Parallel.
  const reviewerMatch = /^(.+):reviewer:(\d+)$/.exec(selected);
  const step = findStep(
    draft.steps,
    reviewerMatch ? reviewerMatch[1] : selected,
  );
  const reviewers = Array.isArray(step?.review?.reviewers)
    ? (step.review.reviewers as unknown[])
    : undefined;
  // A reviewer that is gone after undo or a rule change shows its Review.
  const reviewer =
    reviewerMatch && reviewers && Number(reviewerMatch[2]) < reviewers.length
      ? Number(reviewerMatch[2])
      : undefined;
  const pathCard = picture.cards.find(
    (c) => c.role === "path" && c.id === selected,
  );
  const parallel = pathCard && findStep(draft.steps, pathCard.step);
  const lane = parallel && laneOf(parallel, pathCard.branch!);
  const pathStep = lane?.find((s) => s.id === pathCard!.inner);
  function changePath(change: (lane: Step[]) => Step[]) {
    edit({
      ...draft,
      steps: changeLane(draft.steps, parallel!.id, pathCard!.branch!, change),
    });
  }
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
    return invokeOperation<Workflow>({ op: "loadWorkflow", source });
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
    setConfirm(undefined);
    setError("");
    setValid(false);
    setDraft(next);
  }
  function edit(next: Definition) {
    past.current.push(draft);
    if (past.current.length > 100) past.current.shift();
    future.current = [];
    replace(next);
  }
  function restore(redo = false) {
    const previous = (redo ? future : past).current.pop();
    if (!previous) return;
    (redo ? past : future).current.push(draft);
    replace(previous);
    refresh((g) => g + 1);
  }
  function update(patch: Partial<Step>) {
    if (pathStep)
      return changePath((l) =>
        l.map((s) => (s === pathStep ? { ...s, ...patch } : s)),
      );
    if (!step) return;
    edit({
      ...draft,
      steps: replaceStep(draft.steps, step.id, { ...step, ...patch }),
    });
  }
  // A reviewer goes only while the rule has more than it needs.
  const removeReviewer =
    step?.review &&
    reviewers &&
    reviewer !== undefined &&
    reviewers.length > reviewerCount(step.review.strategy)
      ? () => {
          update({
            review: {
              ...step.review!,
              reviewers: reviewers.filter((_, i) => i !== reviewer),
            },
          });
          select(step.id);
        }
      : undefined;
  // Add after the selected card, or after a card the Step was dropped on.
  function add(
    kind: string,
    after: string | undefined = pathStep ? selected : step?.id,
  ) {
    setAdding(false);
    const ids = new Set(allSteps(draft.steps).map((s) => s.id));
    // A path holds Data, Wait and Agent Steps, in order.
    const path = picture.cards.find((c) => c.role === "path" && c.id === after);
    if (path) {
      if (!pathKinds.includes(kind))
        return setError("A path holds only Data, Wait and Agent Steps.");
      const owner = findStep(draft.steps, path.step)!;
      laneOf(owner, path.branch!)?.forEach((s) => ids.add(s.id));
    }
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
    if (path) {
      edit({
        ...draft,
        steps: changeLane(draft.steps, path.step, path.branch!, (l) =>
          addToLane(l, path.inner!, next),
        ),
      });
      return select(path.step + ":" + path.branch + ":" + id);
    }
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
    if (reviewer !== undefined) return removeReviewer?.();
    if (pathStep) {
      const rest = removeFromLane(lane!, pathStep.id);
      if (typeof rest === "string") return setError(rest);
      changePath(() => rest);
      return select(parallel!.id);
    }
    if (!step) return;
    const steps = removeStep(draft.steps, step.id, {
      result: draft.result,
      files: saved?.files,
    });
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
        await invokeOperation({
          op: "validateWorkflow",
          source,
          definition: draft,
        });
        setValid(true);
        setError("");
        if (action === "run" && saved) onExit(saved, true, savedAny.current);
        return;
      }
      const result =
        action === "reload"
          ? await load(source)
          : await invokeOperation<Workflow>({
              op: "saveWorkflow",
              source,
              definition: draft,
              revision: saved?.revision,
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
        <button
          disabled={disabled}
          title="Validate"
          onClick={() => request("validate")}
        >
          <ShieldCheck className="ed-narrow" />
          <span className="ed-label">Validate</span>
        </button>
        {saved && (
          <button
            disabled={disabled}
            title="Reload"
            onClick={() => request("reload")}
          >
            <RotateCw className="ed-narrow" />
            <span className="ed-label">Reload</span>
          </button>
        )}
        <button
          disabled={disabled}
          title="Save"
          onClick={() => request("save")}
        >
          <Save />
          <span className="ed-label">Save</span>
        </button>
        <button
          className="btn primary"
          disabled={disabled || dirty || !!external}
          title={dirty ? "Save before running" : "Enter Run inputs"}
          onClick={() => request("run")}
        >
          <Play />
          <span className="ed-label">Test run</span>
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
        <pre
          className="ed-source"
          role="region"
          aria-label="Workflow JSON"
          tabIndex={0}
        >
          {JSON.stringify(draft, null, 2)}
        </pre>
      ) : (
        <div className="ed-body">
          <div className={"ed-library" + (adding ? " open" : "")}>
            <b>Add step</b>
            {(pathStep ?? step) && (
              <span className="ed-after">
                After {(pathStep ?? step)!.name || (pathStep ?? step)!.id}
              </span>
            )}
            {library.map(([heading, kinds]) => (
              <Fragment key={heading}>
                <small>{heading}</small>
                {kinds.map((kind) => (
                  <button
                    key={kind}
                    disabled={!!pathStep && !pathKinds.includes(kind)}
                    title={
                      pathStep && !pathKinds.includes(kind)
                        ? "A path holds only Data, Wait and Agent Steps"
                        : undefined
                    }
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
              selected={
                pathStep || reviewer !== undefined ? selected : step?.id
              }
              onSelectCard={(card) =>
                select(
                  card.role === "reviewer" || card.role === "path"
                    ? card.id
                    : card.step,
                )
              }
              onSelectTag={(loop) => select(loop)}
              onSelectEdge={(edge) =>
                // A Loop's limit fallback is set up on the Loop itself.
                edge.step && select(edge.step, edge.kind !== "limit")
              }
              onClear={() => {
                setAdding(false);
                select("");
              }}
              onConnect={connect}
              canStart={canStart}
              canLink={(from, to) => typeof link(from, to) !== "string"}
              onDropStep={(kind, after) =>
                add(
                  kind,
                  after
                    ? after.role === "path"
                      ? after.id
                      : after.step
                    : undefined,
                )
              }
            >
              <div className="cv-tools ed-add">
                <button
                  aria-expanded={adding}
                  onClick={() => setAdding(!adding)}
                >
                  <Plus />
                  Add step
                </button>
              </div>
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
            {pathStep ? (
              <Inspector
                selectReviewer={() => {}}
                source={source}
                promptSaved={() => {}}
                routing={false}
                key={selected + saved?.revision + generation}
                draft={draft}
                step={pathStep}
                update={update}
                files={saved?.files ?? {}}
                error={error}
                remove={remove}
                path={{
                  where:
                    (parallel!.name || parallel!.id) +
                    " · " +
                    (pathCard!.branch === "item"
                      ? "each item"
                      : "path " + pathCard!.branch),
                  options: pathVariables(draft, parallel!, lane!, pathStep),
                }}
              />
            ) : step?.review && reviewers && reviewer !== undefined ? (
              <ReviewerInspector
                key={step.id + reviewer + generation}
                step={step}
                index={reviewer}
                update={update}
                remove={removeReviewer}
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
