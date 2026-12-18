import { ArrowUp, Trash2 } from "lucide-react";
import { variables, parseValue } from "./Fields";
import {
  allSteps,
  changeCondition,
  conditionLabel,
  editMetadata,
  placeOf,
} from "./definition";
import { routeLabel, routesOf } from "../canvas/presentation";
import type { Definition, Route, Step } from "./definition";

export function Routes({
  draft,
  step,
  update,
  error,
}: {
  draft: Definition;
  step: Step;
  update: (patch: Partial<Step>) => void;
  error: string;
}) {
  const options = variables(draft, step, true);
  const routes = step.next ?? [];
  const destination = (id: string) =>
    allSteps(draft.steps).find((s) => s.id === id)?.name || id;
  // A Step routes to Steps of its own list, or back to its Loop.
  const place = placeOf(draft.steps, step.id);
  const loop = place?.loops.at(-1);
  const targets = [
    ...(place?.siblings ?? []).filter((s) => s.id !== step.id),
    ...(loop ? [loop] : []),
  ];
  const targetName = (s: Step) =>
    s === loop
      ? "Back to " + (s.name || s.id) + " · another pass"
      : (s.name || s.id) + " · " + s.id;
  function change(index: number, patch: Partial<Route>) {
    update({
      next: routes.map((edge, i) =>
        i === index ? { ...edge, ...patch } : edge,
      ),
    });
  }
  return (
    <>
      <small>First match wins. Keep the default route last.</small>
      {routesOf(step)
        .filter((edge) => edge.fallbackKind)
        .map((edge) => (
          <p key={edge.fallbackKind} className="ed-summary ed-fallback">
            {routeLabel(edge)} → {destination(edge.to)}
          </p>
        ))}
      {routes.map(({ to, when, metadata }, i) => {
        const mode = !when ? "default" : when.exists ? "exists" : "equals";
        const ref = when?.ref ?? options[0]?.path ?? "";
        const type = options.find((v) => v.path === ref)?.type;
        return (
          <div key={i} className="ed-field">
            <div className="ed-row">
              <b>Route {i + 1}</b>
              <button
                disabled={!i}
                aria-label={"Move route " + (i + 1) + " up"}
                onClick={() => {
                  const next = [...routes];
                  [next[i - 1], next[i]] = [next[i], next[i - 1]];
                  update({ next });
                }}
              >
                <ArrowUp />
              </button>
              <button
                aria-label={"Remove route " + (i + 1)}
                onClick={() =>
                  update({ next: routes.filter((_, n) => n !== i) })
                }
              >
                <Trash2 />
              </button>
            </div>
            <p className="ed-summary">
              {when
                ? "When " + conditionLabel(when)
                : i
                  ? "Otherwise"
                  : "Always"}{" "}
              → {destination(to)}
            </p>
            {when && (
              <label>
                Edge label
                <input
                  name={"edgeLabel-" + i}
                  placeholder={routeLabel({ to, when })}
                  value={
                    typeof metadata?.label === "string" ? metadata.label : ""
                  }
                  onChange={(e) =>
                    change(i, {
                      metadata: editMetadata(metadata, "label", e.target.value),
                    })
                  }
                />
              </label>
            )}
            <label>
              Go to
              <select
                value={to}
                onChange={(e) => change(i, { to: e.target.value })}
              >
                {targets.map((s) => (
                  <option key={s.id} value={s.id}>
                    {targetName(s)}
                  </option>
                ))}
              </select>
            </label>
            <label>
              Condition
              <select
                name={"condition-" + i}
                value={mode}
                onChange={(e) => {
                  const mode = e.target.value;
                  change(i, {
                    when:
                      mode === "default"
                        ? undefined
                        : changeCondition(when, ref, mode === "exists"),
                  });
                }}
              >
                <option value="default">Default</option>
                <option value="exists">Exists</option>
                <option value="equals">Equals</option>
              </select>
            </label>
            {when && (
              <label>
                Variable
                <select
                  value={when.ref}
                  onChange={(e) =>
                    change(i, { when: { ...when, ref: e.target.value } })
                  }
                >
                  {!type && (
                    <option value={when.ref}>
                      {when.ref || "Choose an input or output"}
                    </option>
                  )}
                  {options.map((v) => (
                    <option key={v.path} value={v.path}>
                      {v.path} · {v.type}
                    </option>
                  ))}
                </select>
              </label>
            )}
            {mode === "equals" &&
              when &&
              (["equals", "fallback"] as const).map((key) => {
                const value = when[key];
                return (
                  <label key={key}>
                    {key === "equals" ? "Value" : "Fallback (optional)"} ·{" "}
                    {type ?? "JSON"}
                    <input
                      name={key + "-" + i}
                      value={
                        typeof value === "string"
                          ? value
                          : (JSON.stringify(value) ?? "")
                      }
                      onChange={(e) =>
                        change(i, {
                          when: {
                            ...when,
                            [key]:
                              key === "fallback" && !e.target.value
                                ? undefined
                                : parseValue(e.target.value, type),
                          },
                        })
                      }
                    />
                  </label>
                );
              })}
            {error.includes(step.id + ".next[" + i + "]") && (
              <span role="alert">{error}</span>
            )}
          </div>
        );
      })}
      <label>
        Connect to
        <select
          value=""
          onChange={(e) =>
            update({ next: [...routes, { to: e.target.value }] })
          }
        >
          <option value="" disabled>
            Select a Step…
          </option>
          {targets.map((s) => (
            <option key={s.id} value={s.id}>
              {targetName(s)}
            </option>
          ))}
        </select>
      </label>
    </>
  );
}
