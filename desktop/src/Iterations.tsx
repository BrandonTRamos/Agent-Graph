import { HumanData, humanize } from "./HumanData";
import { useState } from "react";
import { Status, reason } from "./presentation";
import { evidence, hidden, restricted, redact } from "./evidence";
import {
  latest,
  statusOf,
  words,
  type LoopRun,
  type Status as State,
} from "./canvas/runState";
import type { Step as StepDef } from "./editor/definition";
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
        {pause.limit} Iterations complete. The last pass asked for another.
        Extend this Run or cancel.
      </p>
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

const outcomes: Record<string, string> = {
  repeat: "Routed back",
  exit: "Ended",
  pause: "Routed back · Paused at limit",
  fallback: "Routed back · Took the fallback",
  fail: "Routed back · Failed at limit",
};

// A pass in words: how the Loop decided after it, or else how its own Run
// stands, so a pass that failed or was cancelled never reads as running.
function passState(state: State | undefined, outcome?: string) {
  if (outcome) return outcomes[outcome] ?? humanize(outcome);
  if (state === "succeeded") return "Ended";
  return state ? words[state] : "Running";
}

// The pass picker of an inline Loop. The body cards on the canvas draw the
// chosen pass; each pass tells how it ended. Latest follows each new pass.
export function Passes({
  loop,
  events,
  choose,
  replay,
}: {
  loop: LoopRun;
  events: Activity[];
  choose: (pass?: number) => void;
  replay: boolean;
}) {
  if (!loop.passes) return <p>No pass yet · Limit {loop.limit}</p>;
  const ended = (pass: number) =>
    events.filter((e) => e.iteration === pass).at(-1);
  const shown = ended(loop.pass);
  return (
    <section className="passes" aria-label="Passes">
      <p>
        {loop.passes} of {loop.limit} passes run ·{" "}
        {Math.max(0, loop.limit - loop.passes)} left
      </p>
      <div className="row">
        <button
          className="btn"
          aria-pressed={!loop.pinned}
          title="Show each new pass as it starts"
          onClick={() => choose(undefined)}
        >
          Latest
        </button>
        {Array.from({ length: loop.passes }, (_, i) => i + 1).map((pass) => (
          <button
            key={pass}
            className="btn"
            aria-pressed={loop.pinned && pass === loop.pass}
            onClick={() => choose(pass)}
          >
            Pass {pass} ·{" "}
            {passState(loop.states[pass - 1], ended(pass)?.outcome)}
          </button>
        ))}
      </div>
      {shown?.reason && <p>{redact(shown.reason)}</p>}
      {loop.paused && !replay && (
        <p role="status">
          Paused at the limit. Extend the Loop above to run another pass.
        </p>
      )}
    </section>
  );
}

function summary(run: Run, step: Step) {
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
  return humanize(attempt.status);
}

// Runs stored before Loop bodies were inline repeated another file, which
// has no cards. Their passes read as a list.
export function Iterations({
  step,
  def,
  events,
}: {
  step: Step;
  def?: StepDef;
  events: Activity[];
}) {
  const [selected, choose] = useState<number>();
  const calls = step.iterations ?? [];
  const latestVisible = calls
    .map((c, i) => (c && !restricted(c) ? i + 1 : 0))
    .filter(Boolean)
    .at(-1);
  const iteration = selected ?? latestVisible ?? 1;
  const child = calls[iteration - 1];
  const decision = events.find(
    (e) =>
      !restricted(e) &&
      !e.callPath?.length &&
      !e.branchId &&
      e.kind === "loopEvaluated" &&
      e.iteration === iteration,
  );
  const limit =
    decision?.limit ?? step.limit ?? def?.loop?.maxIterations ?? calls.length;
  const visible = child && !restricted(child) ? child : undefined;
  return (
    <>
      <h3>Iterations</h3>
      <p>{visible ? `Iteration ${iteration} of ${limit}` : `Limit ${limit}`}</p>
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
      {visible ? (
        <div key={iteration}>
          <Status value={visible.status} />
          {decision?.reason && <p>{redact(decision.reason)}</p>}
          {decision?.value !== undefined && (
            <HumanData label="Condition value" value={decision.value} />
          )}
          <div className="iteration-steps">
            {visible.steps
              .filter((s) => !restricted(s))
              .map((s) => (
                <div key={s.id}>
                  <div className="row">
                    <b className="copy">{humanize(s.name ?? s.id)}</b>
                    <Status value={statusOf(visible, s)} />
                  </div>
                  <p>{summary(visible, s)}</p>
                </div>
              ))}
          </div>
          <HumanData label="Inputs" value={visible.inputs} />
          <HumanData label="Returned outputs" value={visible.outputs} />
        </div>
      ) : (
        <p>{calls.length ? "Restricted" : "No iterations yet"}</p>
      )}
    </>
  );
}
