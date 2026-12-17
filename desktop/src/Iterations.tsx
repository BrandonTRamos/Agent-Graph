import { SessionControls } from "./Session";
import { useState } from "react";
import { Status } from "./presentation";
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
      <h2>Loop limit reached · {pause.stepId}</h2>
      <p>
        {pause.limit} Iterations complete. The stopping condition is still
        unmet. Extend this Run or cancel.
      </p>
      <code>{evidence(pause.until)}</code>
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

export function Iterations({
  step,
  events,
  snapshot,
  depth = 0,
}: {
  step: Step;
  events: Activity[];
  snapshot?: Run["snapshot"];
  depth?: number;
}) {
  const [selected, choose] = useState<number>();
  const calls = step.iterations ?? [];
  const index = selected ?? calls.length - 1;
  const child = calls[index];
  const def = snapshot?.definition.steps?.find((s) => s.id === step.id);
  const inner = snapshot?.children?.[step.id];
  const decision = events.find(
    (e) =>
      !restricted(e) &&
      e.kind === "loopEvaluated" &&
      e.iteration === index + 1 &&
      (e.callPath?.length ?? 0) === depth,
  );
  const limit = decision?.limit ?? step.limit ?? def?.loop?.maxIterations ?? 5;
  const remaining = decision?.remaining ?? Math.max(0, limit - index - 1);
  const routes = events.filter(
    (e) =>
      !restricted(e) &&
      e.kind === "routed" &&
      e.callPath?.length === depth + 1 &&
      e.callPath[depth].iteration === index + 1,
  );
  if (!def?.subworkflow && !child) return null;
  return (
    <>
      <h3>{inner?.source?.file ?? def?.subworkflow?.file}</h3>
      {def?.loop && (
        <p>
          {child
            ? `Iteration ${index + 1} of ${limit} · ${remaining} remaining`
            : `Limit ${limit}`}{" "}
          · {def.loop.onLimit ?? "pause"} · Stop when {evidence(def.loop.until)}
        </p>
      )}
      <div className="row" style={{ flexWrap: "wrap" }}>
        {calls.map((c, i) =>
          restricted(c) ? null : (
            <button
              className="btn"
              key={i}
              aria-pressed={index === i}
              onClick={() => choose(i)}
            >
              Iteration {i + 1}
            </button>
          ),
        )}
      </div>
      {child && !restricted(child) && (
        <div key={index}>
          <Status value={child.status} />
          {decision?.reason && (
            <p>
              {redact(decision.reason)} · {evidence(decision.value)}
            </p>
          )}
          <h3>Inputs</h3>
          <pre>{evidence(child.inputs)}</pre>
          <h3>Returned outputs</h3>
          <pre>{evidence(child.outputs)}</pre>
          {child.steps
            .filter((s) => !restricted(s))
            .map((s) => (
              <article key={s.id}>
                <b>{s.id}</b>
                {!s.attempts.length && (
                  <p>
                    {child.status === "succeeded"
                      ? "Skipped · no output"
                      : "No Attempt yet"}
                  </p>
                )}
                {s.attempts
                  .filter((a) => !restricted(a))
                  .map((a) => (
                    <details key={a.number}>
                      <summary>
                        Attempt {a.number} · {a.status}
                      </summary>
                      <pre>{evidence(a)}</pre>
                      {routes
                        .filter(
                          (e) =>
                            e.callPath![depth].stepId === s.id &&
                            e.callPath![depth].attempt === a.number,
                        )
                        .map((e) => (
                          <div key={e.seq}>
                            {e.reason && <p>{redact(e.reason)}</p>}
                            {!!e.conditions?.length && (
                              <pre>{evidence(e.conditions)}</pre>
                            )}
                            <p>→ {e.to ?? "End"}</p>
                          </div>
                        ))}
                      {a.status === "running" && a.session && (
                        <SessionControls
                          key={a.session.turn}
                          id={child.id}
                          session={a.session}
                        />
                      )}
                    </details>
                  ))}
                {s.parallel && <pre>{evidence(s.parallel)}</pre>}
                {s.iterations && (
                  <Iterations
                    step={s}
                    events={events.filter(
                      (e) =>
                        e.callPath?.[depth]?.iteration === index + 1 &&
                        e.callPath[depth].stepId === s.id,
                    )}
                    depth={depth + 1}
                    snapshot={inner}
                  />
                )}
              </article>
            ))}
        </div>
      )}
    </>
  );
}
