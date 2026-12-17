import { useState, useEffect, useRef } from "react";
import { invokeOperation as invoke } from "../service";
import { Fields, Mapping, parseValue, variables } from "./Fields";
import { allSteps, changeCondition, conditionLabel } from "./definition";
import type { Definition, Route, Step, Schema, Workflow } from "./definition";

const empty: Schema = { type: "object", properties: {} };

export function Returns({
  draft,
  edit,
}: {
  draft: Definition;
  edit: (value: Definition) => void;
}) {
  const outputs = draft.outputs ?? empty;
  const result = draft.result ?? {};
  const options = variables(draft, { id: "", outputs, result }).filter(
    (v) => !v.path.startsWith("steps."),
  );
  for (const s of allSteps(draft.steps))
    for (const [name, field] of Object.entries(s.outputs?.properties ?? {}))
      options.push({
        path: "steps." + s.id + ".outputs." + name,
        type: field.type,
      });
  return (
    <>
      <b>Workflow outputs</b>
      <small>Declare the values returned to a parent Workflow.</small>
      <Fields
        kind="output"
        schema={outputs}
        change={(schema, removed) => {
          const next = { ...result };
          if (removed) delete next[removed];
          edit({ ...draft, outputs: schema, result: next });
        }}
      />
      {!draft.outputs && (
        <button onClick={() => edit({ ...draft, outputs, result })}>
          Return an empty object
        </button>
      )}
      {Object.entries(outputs.properties).map(([name, field]) => (
        <Mapping
          key={name}
          {...{ name, field, options }}
          step={{ id: "", outputs, result }}
          update={(patch) => edit({ ...draft, result: patch.result })}
        />
      ))}
    </>
  );
}

export function CallSetup({
  draft,
  step,
  update,
  project,
  onOpenSubworkflow,
}: {
  draft: Definition;
  step: Step;
  update: (value: Partial<Step>) => void;
  project?: string;
  onOpenSubworkflow: (step: Step) => void;
}) {
  const call = step.subworkflow!;
  const [inputs, setInputs] = useState<Schema>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const current = useRef(true);
  useEffect(() => {
    current.current = true;
    return () => {
      current.current = false;
    };
  }, []);
  async function load() {
    setBusy(true);
    setError("");
    try {
      const source = {
        file: call.file,
        project: call.scope === "project" ? project : undefined,
      };
      const { definition } = await invoke<Workflow>("act", {
        operation: { op: "loadWorkflow", source },
      });
      if (!current.current) return;
      if (!definition.outputs)
        throw "Declare Workflow outputs in the child first.";
      setInputs(definition.inputs);
      update({ outputs: definition.outputs });
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  // A Subworkflow Loop always stops on until.
  const loop = step.loop as
    | (NonNullable<Step["loop"]> & { until: NonNullable<Route["when"]> })
    | undefined;
  const atLimit =
    loop?.onLimit === "fail"
      ? "fail the run"
      : loop?.onLimit === "fallback"
        ? "go to " +
          (draft.steps.find((s) => s.id === loop.fallback)?.name ||
            loop.fallback ||
            "the fallback step")
        : "pause for an extension";
  const options = variables(draft, step, true);
  const type = options.find((v) => v.path === loop?.until.ref)?.type;
  return (
    <>
      <fieldset disabled={busy} style={{ border: 0, padding: 0, minWidth: 0 }}>
        <label>
          Scope
          <select
            value={call.scope}
            onChange={(e) => {
              setInputs(undefined);
              update({ subworkflow: { ...call, scope: e.target.value } });
            }}
          >
            <option value="global">Global</option>
            <option disabled={!project} value="project">
              Project
            </option>
          </select>
        </label>
        <label>
          Workflow file
          <input
            name="childFile"
            value={call.file}
            placeholder="check.workflow.json"
            onChange={(e) => {
              setInputs(undefined);
              update({ subworkflow: { ...call, file: e.target.value } });
            }}
          />
        </label>
        <div className="ed-call-actions">
          <button onClick={load} disabled={!call.file}>
            Load contract
          </button>
          {call.file && (
            <button onClick={() => onOpenSubworkflow(step)}>
              Open subworkflow in editor
            </button>
          )}
        </div>
        {error && <p role="alert">{error}</p>}
        {inputs ? (
          Object.entries(inputs.properties).map(([name, field]) => (
            <Mapping
              key={name}
              {...{ name, field }}
              options={variables(draft, step)}
              step={{ id: step.id, outputs: inputs, result: call.inputs }}
              update={(patch) =>
                update({ subworkflow: { ...call, inputs: patch.result! } })
              }
            />
          ))
        ) : (
          <pre>{JSON.stringify(call.inputs, null, 2)}</pre>
        )}
        <p>Returns</p>
        {Object.entries(step.outputs?.properties ?? {}).map(([key, field]) => (
          <div key={key}>
            {key} · {field.type}
          </div>
        ))}
      </fieldset>
      {loop && (
        <>
          <p className="ed-summary">
            Repeat up to {loop.maxIterations ?? 5} times until{" "}
            {conditionLabel(loop.until)}. If the limit is reached, {atLimit}.
          </p>
          <label>
            Stop when
            <select
              value={loop.until.ref}
              onChange={(e) =>
                update({
                  loop: {
                    ...loop,
                    until: changeCondition(loop.until, e.target.value, false),
                  },
                })
              }
            >
              {options.map((v) => (
                <option key={v.path} value={v.path}>
                  {v.path} · {v.type}
                </option>
              ))}
            </select>
          </label>
          <label className="ed-check">
            <input
              type="checkbox"
              checked={!!loop.until.exists}
              onChange={(e) =>
                update({
                  loop: {
                    ...loop,
                    until: changeCondition(
                      loop.until,
                      loop.until.ref,
                      e.target.checked,
                    ),
                  },
                })
              }
            />{" "}
            Stop if present
          </label>
          {!loop.until.exists &&
            (["equals", "fallback"] as const).map((key) => {
              const value = loop.until[key];
              return (
                <label key={key}>
                  {key === "equals" ? "Equals" : "Missing value fallback"}
                  <input
                    name={key === "equals" ? "untilValue" : "untilFallback"}
                    value={
                      typeof value === "string"
                        ? value
                        : (JSON.stringify(value) ?? "")
                    }
                    onChange={(e) =>
                      update({
                        loop: {
                          ...loop,
                          until: {
                            ...loop.until,
                            [key]:
                              key === "fallback" && !e.target.value
                                ? undefined
                                : parseValue(e.target.value, type),
                          },
                        },
                      })
                    }
                  />
                </label>
              );
            })}
          <label>
            Maximum Iterations
            <input
              type="number"
              min="1"
              value={loop.maxIterations ?? ""}
              placeholder="5"
              onChange={(e) =>
                update({
                  loop: {
                    ...loop,
                    maxIterations: e.target.value
                      ? Number(e.target.value)
                      : undefined,
                  },
                })
              }
            />
          </label>
          <label>
            At limit
            <select
              value={loop.onLimit ?? "pause"}
              onChange={(e) =>
                update({
                  loop: {
                    ...loop,
                    onLimit: e.target.value,
                    fallback: e.target.value === "fallback" ? "" : undefined,
                  },
                })
              }
            >
              <option value="pause">Pause for extension</option>
              <option value="fail">Fail Run</option>
              <option value="fallback">Follow fallback</option>
            </select>
          </label>
          {loop.onLimit === "fallback" && (
            <label>
              Fallback Step
              <select
                value={loop.fallback ?? ""}
                onChange={(e) =>
                  update({ loop: { ...loop, fallback: e.target.value } })
                }
              >
                <option value="">Choose a Step</option>
                {draft.steps
                  .filter((s) => s !== step)
                  .map((s) => (
                    <option key={s.id} value={s.id}>
                      {s.name} · {s.id}
                    </option>
                  ))}
              </select>
            </label>
          )}
        </>
      )}
    </>
  );
}
