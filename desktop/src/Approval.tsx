import { useId, useRef, useState } from "react";
import { ShieldAlert, ShieldCheck } from "lucide-react";
import { evidence, redact } from "./evidence";
import { approvalWords, changeWords, type ChangeWords } from "./approvalWords";
import { title } from "./presentation";
import type { Run, DecisionAction } from "./service";
import "./approval.css";

export const trustNames = {
  onChange: "Approve on change",
  everyRun: "Approve every run",
  trusted: "Trusted",
};

function Change({ change }: { change: ChangeWords }) {
  const { path, subject, before, after } = change;
  const short = [before, after].every(
    (value) => !value || (value.length <= 60 && !value.includes("\n")),
  );
  return (
    <li>
      {subject ? <b title={path}>{subject}</b> : <code>{path}</code>}
      {subject && short ? (
        <span>
          {before ?? "Not set"} → {after ?? "Not set"}
        </span>
      ) : (
        <>
          {before !== undefined && <pre className="removed">− {before}</pre>}
          {after !== undefined && <pre className="added">+ {after}</pre>}
        </>
      )}
    </li>
  );
}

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
  const [missing, setMissing] = useState(false);
  const [remember, setRemember] = useState(false);
  const field = useRef<HTMLInputElement>(null);
  const id = useId();
  const auth = run.authorization;
  const pending = auth?.pending;
  const words = approvalWords(run);
  if (!auth || !pending || !words) return null;
  const source = pending.source ?? run.snapshot?.source;
  const scope = pending.call ?? auth;
  const full = pending.kind === "fullAccess";
  const changes = words.explanation ? [] : changeWords(run);
  const Icon = full ? ShieldAlert : ShieldCheck;
  function decide(approve: boolean) {
    if (!reason.trim()) {
      setMissing(true);
      field.current?.focus();
      return;
    }
    act({
      op: "decide",
      id: run.id,
      decision: pending!.id,
      approve,
      reason: reason.trim(),
      remember: approve && full && remember,
    });
  }
  return (
    <section className="approval" aria-labelledby={id + "question"}>
      <div>
        <h2 id={id + "question"}>
          <Icon aria-hidden />
          {words.question}
        </h2>
        <p>{redact(title(run))} is paused until you decide.</p>
      </div>
      {full && (
        <p className="warning">
          <b>Full access bypasses Workflow controls.</b> It can read, change or
          expose any file or credential this account can reach.
        </p>
      )}
      <dl>
        {pending.kind === "gate" && (
          <div>
            <dt>Requested action</dt>
            <dd>{redact(pending.detail)}</dd>
          </div>
        )}
        {pending.kind === "start" && (
          <div>
            <dt>What changed</dt>
            <dd>
              {words.explanation}
              {changes.length > 0 && (
                <ul
                  className="changes"
                  aria-label="What changed"
                  // Keyboard users scroll a long list from here.
                  tabIndex={0}
                >
                  {changes.map((change) => (
                    <Change key={change.path} change={change} />
                  ))}
                </ul>
              )}
            </dd>
          </div>
        )}
        <div>
          <dt>Approve</dt>
          <dd>{words.approving}</dd>
        </div>
        <div>
          <dt>Reject</dt>
          <dd>{words.rejecting}</dd>
        </div>
      </dl>
      {full && (
        <label className="remember">
          <input
            type="checkbox"
            checked={remember}
            onChange={(e) => setRemember(e.target.checked)}
          />
          Remember Full access for this exact revision
        </label>
      )}
      <div className="reason">
        <label htmlFor={id + "reason"}>Reason (required)</label>
        <input
          id={id + "reason"}
          ref={field}
          name="decisionReason"
          value={reason}
          required
          aria-invalid={missing}
          aria-describedby={id + "hint"}
          onChange={(e) => {
            setReason(e.target.value);
            setMissing(false);
          }}
        />
        <small id={id + "hint"} className={missing ? "missing" : undefined}>
          {missing
            ? "Enter a reason before you approve or reject."
            : "Saved in the Run history."}
        </small>
      </div>
      <div className="row">
        <button
          className="btn primary"
          disabled={disabled}
          onClick={() => decide(true)}
        >
          {words.approve}
        </button>
        <button
          className="btn cancel"
          disabled={disabled}
          onClick={() => decide(false)}
        >
          {words.reject}
        </button>
      </div>
      <details>
        <summary>Technical details</summary>
        <dl>
          <div>
            <dt>Source</dt>
            <dd>
              {source?.project ?? "Global"} / {source?.file}
            </dd>
          </div>
          <div>
            <dt>Step ID</dt>
            <dd>
              <code>{pending.call?.stepId ?? pending.stepId}</code>
              {pending.call &&
                ` in ${pending.stepId}, Iteration ${pending.call.iteration}`}
            </dd>
          </div>
          <div>
            <dt>Revision</dt>
            <dd>
              <code>{scope.revision}</code>
            </dd>
          </div>
          <div>
            <dt>Trust Level</dt>
            <dd>{trustNames[scope.trust]}</dd>
          </div>
        </dl>
        {/* An inline Loop pass has no inputs of its own. */}
        {pending.call?.inputs != null && (
          <>
            <h3>Pass inputs</h3>
            <pre>{evidence(pending.call.inputs)}</pre>
          </>
        )}
        <h3>Run inputs and frozen files</h3>
        <pre>{evidence(run.snapshot)}</pre>
      </details>
    </section>
  );
}
