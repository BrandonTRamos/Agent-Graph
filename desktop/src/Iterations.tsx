import { HumanData } from "./HumanData";
import {
  canInspect,
  definition,
  formatCondition,
  hidden,
  loopLimit,
  stepSummary,
  stepTitle,
} from "./stepMeta";
import { useState } from "react";
import { Status, latest, reason, stateOf } from "./presentation";
import { evidence, restricted, redact } from "./evidence";
import type { Step, Activity, Run, Extension } from "./service";

export function LoopPause({
  run,
  disabled,
  act,
}: {
  run: Run;
  disabled: boolean;
  act: (op: Extension) => Promise<number | undefined>;
}) {
  const [reason, setReason] = useState("");
  const [additional, setAdditional] = useState(1);
  const pause = run.loopPause!;
  return (
    <section className="approval" aria-label="Loop limit">
      <h2>Loop limit reached · {redact(pause.stepId)}</h2>
      <p>
        {pause.limit} Iterations complete.{" "}
        {pause.until
          ? "The stopping condition is still unmet."
          : "The last pass asked for another."}{" "}
        Extend this Run or cancel.
      </p>
      {!!pause.until && <p>Stop when {formatCondition(pause.until)}</p>}
      <div className="row">
        <label>
          Extra Iterations{" "}
          <input
            type="number"
            min={1}
            value={additional}
            onChange={(e) => setAdditional(Number(e.target.value))}
          />
        </label>
        <label>
          Reason{" "}
          <input
            name="extensionReason"
            value={reason}
            onChange={(e) => setReason(e.target.value)}
          />
        </label>
        <button
          className="btn primary"
          disabled={
            disabled ||
            !reason.trim() ||
            additional < 1 ||
            !Number.isInteger(additional)
          }
          onClick={() =>
            act({
              op: "extendLoop",
              id: run.id,
              decision: pause.id,
              additional,
              reason: reason.trim(),
            })
          }
        >
          Extend Loop
        </button>
      </div>
    </section>
  );
}

function childSummary(run: Run, step: Step) {
  const attempt = latest(step);
  if (!attempt)
    return step.attempts.length
      ? "Restricted"
      : run.status === "succeeded"
        ? "Skipped · no output"
        : "No Attempt yet";
  const why = reason(attempt) || (step.reason && redact(step.reason));
  if (why) return why;
  const output = attempt.outputs ?? attempt.output;
  if (typeof output === "string" && output) return redact(output).slice(0, 140);
  if (output && typeof output === "object" && !hidden(output)) {
    const safe = JSON.parse(evidence({ output })).output;
    for (const key of ["summary", "message", "reason", "status", "verdict"]) {
      if (typeof safe[key] === "string") return safe[key].slice(0, 140);
    }
  }
  return stepSummary(
    definition(run, step),
    step,
    run.snapshot?.children?.[step.id],
  );
}

export function Iterations({
  step,
  events,
  snapshot,
  onOpenGraph,
}: {
  step: Step;
  events: Activity[];
  snapshot?: Run["snapshot"];
  onOpenGraph: (stepId: string, iteration: number) => void;
}) {
  const [selected, choose] = useState<number>();
  const calls = step.iterations ?? [];
  const latestVisible = calls
    .map((c, i) => (c && !restricted(c) ? i + 1 : 0))
    .filter(Boolean)
    .at(-1);
  const iteration = selected ?? latestVisible ?? 1;
  const child = calls[iteration - 1];
  const raw = snapshot?.definition.steps?.find((s) => s.id === step.id);
  const def = hidden(raw) ? undefined : raw;
  const inner =
    (child && !restricted(child) && child.snapshot) ||
    snapshot?.children?.[step.id];
  const decision = events.find(
    (e) =>
      !restricted(e) &&
      !e.callPath?.length &&
      !e.branchId &&
      e.kind === "loopEvaluated" &&
      e.iteration === iteration,
  );
  const limit = decision?.limit ?? loopLimit(def, step);
  const remaining = decision?.remaining ?? Math.max(0, limit - iteration);
  const visibleChild =
    child && !restricted(child)
      ? { ...child, snapshot: hidden(inner) ? undefined : inner }
      : undefined;
  return (
    <>
      <h3>
        {redact(
          (!hidden(raw) &&
            !def?.loop?.steps &&
            !hidden(def?.subworkflow) &&
            ((!hidden(inner) &&
              !hidden(inner?.source) &&
              inner?.source?.file) ||
              def?.subworkflow?.file)) ||
            "Iterations",
        )}
      </h3>
      {def?.loop && !hidden(def.loop) && (
        <p>
          {child
            ? `Iteration ${iteration} of ${limit} · ${remaining} remaining`
            : `Limit ${limit}`}
          {" · "}
          {redact(def.loop.onLimit ?? "pause")}
          {!!def.loop.until &&
            " · Stop when " + formatCondition(def.loop.until)}
        </p>
      )}
      <div className="row iteration-picker">
        {calls.map((c, i) =>
          restricted(c) ? null : (
            <button
              className="btn"
              key={i}
              aria-pressed={iteration === i + 1}
              onClick={() => choose(i + 1)}
            >
              Iteration {i + 1}
            </button>
          ),
        )}
      </div>
      {visibleChild ? (
        <div key={iteration}>
          <div className="row">
            <Status value={visibleChild.status} />
            {canInspect(child, inner) && (
              <button
                className="open-inner"
                onClick={() => onOpenGraph(step.id, iteration)}
              >
                Inspect in graph →
              </button>
            )}
          </div>
          {decision?.reason && <p>{redact(decision.reason)}</p>}
          {decision?.value !== undefined && (
            <HumanData label="Condition value" value={decision.value} />
          )}
          <div className="iteration-steps">
            {visibleChild.steps
              .filter((s) => !restricted(s))
              .map((s) => (
                <div key={s.id}>
                  <div className="row">
                    <b className="copy">
                      {stepTitle(definition(visibleChild, s), s)}
                    </b>
                    <Status value={stateOf(visibleChild, s)} />
                  </div>
                  <p>{childSummary(visibleChild, s)}</p>
                  {s.attempts
                    .filter((a) => !restricted(a))
                    .map((a) => (
                      <details key={a.number}>
                        <summary>
                          Attempt {a.number} · {a.status}
                        </summary>
                        <HumanData
                          value={a.outputs ?? a.output ?? a.error ?? a.reason}
                        />
                      </details>
                    ))}
                </div>
              ))}
          </div>
          {/* An inline Loop pass shares the Run's scope and returns nothing. */}
          {!def?.loop?.steps && (
            <>
              <HumanData label="Inputs" value={visibleChild.inputs} />
              <HumanData
                label="Returned outputs"
                value={visibleChild.outputs}
              />
            </>
          )}
        </div>
      ) : (
        <p>{calls.length ? "Restricted" : "No iterations yet"}</p>
      )}
    </>
  );
}
