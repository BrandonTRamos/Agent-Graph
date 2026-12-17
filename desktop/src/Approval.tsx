import { useState } from "react";
import { ShieldCheck } from "lucide-react";
import { evidence, redact } from "./evidence";
import type { Run, DecisionAction } from "./service";
import "./approval.css";

export const trustNames = {
  onChange: "Approve on change",
  everyRun: "Approve every run",
  trusted: "Trusted",
};

export function Approval({
  run,
  disabled,
  act,
}: {
  run: Run;
  disabled: boolean;
  act: (operation: DecisionAction) => Promise<number | undefined>;
}) {
  const [reason, setReason] = useState("");
  const [remember, setRemember] = useState(false);
  const auth = run.authorization;
  const pending = auth?.pending;
  if (!auth || !pending) return null;
  const source = pending.source ?? run.snapshot?.source;
  const scope = pending.call ?? auth;
  const full = pending.kind === "fullAccess";
  const start = pending.kind === "start";
  const decide = (approve: boolean) =>
    act({
      op: "decide",
      id: run.id,
      decision: pending.id,
      approve,
      reason: reason.trim(),
      remember: approve && full && remember,
    });
  return (
    <section className="approval" aria-label="Pending decision">
      <div className="row">
        <h2>
          <ShieldCheck />
          {start
            ? "Review execution"
            : full
              ? "Authorize Full access"
              : "Human Approval Gate"}
        </h2>
        <span>{trustNames[scope.trust]}</span>
      </div>
      <small>
        {source?.project ?? "Global"} / {source?.file} · {pending.stepId} ·{" "}
        <code title={scope.revision}>{scope.revision.slice(0, 12)}</code>
      </small>
      {pending.call && (
        <p>
          Iteration {pending.call.iteration} · {pending.call.stepId}
          {/* An inline Loop pass has no inputs of its own. */}
          {pending.call.inputs != null &&
            ` · Inputs ${evidence(pending.call.inputs)}`}
        </p>
      )}
      <p>
        {start ? (
          scope.trust === "everyRun" ? (
            "Approve this Run only."
          ) : (
            "Allow this execution revision to run again without a start review."
          )
        ) : full ? (
          "All Full access Steps in this Run can reach host files and credentials outside Workflow controls."
        ) : (
          <>
            Allow this Attempt to proceed. The Workflow requests “
            {redact(pending.detail)}”.
          </>
        )}{" "}
        Rejection stops this Run before the Step starts.
      </p>
      {start && (
        <div className="changes">
          <b>Execution changes</b>
          {!pending.changes.length && <p>No changes since approval.</p>}
          {pending.changes.map((change) => (
            <div key={change.path}>
              <code>{change.path || "Initial revision"}</code>
              {"before" in change && (
                <pre className="removed">− {evidence(change.before)}</pre>
              )}
              {"after" in change && (
                <pre className="added">+ {evidence(change.after)}</pre>
              )}
            </div>
          ))}
        </div>
      )}
      <details>
        <summary>Run inputs and frozen files</summary>
        <pre>{evidence(run.snapshot)}</pre>
      </details>
      {full && (
        <label>
          <input
            type="checkbox"
            checked={remember}
            onChange={(e) => setRemember(e.target.checked)}
          />
          Remember Full access for this exact revision
        </label>
      )}
      <div className="row">
        <label>
          Reason{" "}
          <input
            name="decisionReason"
            value={reason}
            onChange={(e) => setReason(e.target.value)}
            placeholder="Explain your decision"
          />
        </label>
        <button
          className="btn cancel"
          disabled={disabled || !reason.trim()}
          onClick={() => decide(false)}
        >
          Reject
        </button>
        <button
          className="btn primary"
          disabled={disabled || !reason.trim()}
          onClick={() => decide(true)}
        >
          {full ? "Allow Full access" : "Approve"}
        </button>
      </div>
    </section>
  );
}
