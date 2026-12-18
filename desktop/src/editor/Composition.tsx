import { Fields, Mapping, variables } from "./Fields";
import { allSteps, leadsTo, placeOf } from "./definition";
import type { Definition, Step, Schema } from "./definition";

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
      <small>Declare the values this Workflow returns.</small>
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

// A Loop repeats its inline body while a Step routes back to the Loop.
export function LoopSetup({
  draft,
  step,
  update,
}: {
  draft: Definition;
  step: Step;
  update: (value: Partial<Step>) => void;
}) {
  const loop = step.loop!;
  // The fallback is a Step beside the Loop, in its own list, that does not
  // lead back to it.
  const siblings = placeOf(draft.steps, step.id)?.siblings ?? [];
  const fallbacks = siblings.filter(
    (s) => s !== step && !leadsTo(siblings, s.id, step.id),
  );
  const atLimit =
    loop.onLimit === "fail"
      ? "fail the run"
      : loop.onLimit === "fallback"
        ? "go to " +
          (siblings.find((s) => s.id === loop.fallback)?.name ||
            loop.fallback ||
            "the fallback step")
        : "pause for an extension";
  return (
    <>
      <p className="ed-summary">
        Run the {loop.steps.length} Steps inside up to {loop.maxIterations ?? 5}{" "}
        times. A Step that routes back to this Loop asks for another pass. If
        the limit is reached, {atLimit}.
      </p>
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
            name="loopFallback"
            value={loop.fallback ?? ""}
            onChange={(e) =>
              update({ loop: { ...loop, fallback: e.target.value } })
            }
          >
            <option value="">Choose a Step</option>
            {fallbacks.map((s) => (
              <option key={s.id} value={s.id}>
                {s.name || s.id} · {s.id}
              </option>
            ))}
          </select>
        </label>
      )}
    </>
  );
}
