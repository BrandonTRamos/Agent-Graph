import { evidence, redact, restricted } from "./evidence";
import { Status } from "./presentation";
import type { Visibility } from "./evidence";
import type { Step, Run } from "./service";
import "./parallel.css";

interface Branch extends Visibility {
  id: string;
  status:
    "ready" | "blocked" | "running" | "succeeded" | "failed" | "cancelled";
  current: number;
  milestones: string[];
  waitingFor: { branchId: string; milestone: string }[];
  steps: Step[];
}

export interface Batch extends Visibility {
  concurrency: number;
  branches: Branch[];
}

export function capacity(batch: Batch) {
  const active = batch.branches.filter(
    (b) => !restricted(b) && b.status === "running",
  );
  return batch.concurrency
    ? `${active.length} / ${batch.concurrency} active`
    : `${active.length} active`;
}

function action(branch: Branch, status: Run["status"]) {
  if (branch.waitingFor.length) {
    return (
      "Waiting for " +
      branch.waitingFor
        .map((d) => redact(d.branchId) + " · " + redact(d.milestone))
        .join(", ")
    );
  }
  if (branch.status === "ready")
    return status === "running"
      ? "Waiting for capacity"
      : "Ready when the Run resumes";
  const current = branch.steps[branch.current];
  return current && !restricted(current) ? redact(current.id) : undefined;
}

export function ParallelBranches({
  batch,
  status,
}: {
  batch: Batch;
  status: Run["status"];
}) {
  return (
    <section className="branch-list" aria-label="Parallel Branches">
      <div className="row">
        <h3 className="copy">Parallel Branches</h3>
        <small>{capacity(batch)}</small>
      </div>
      {batch.branches
        .filter((b) => !restricted(b))
        .map((branch) => (
          <details key={branch.id}>
            <summary>
              <Status value={branch.status} />
              <b>{redact(branch.id)}</b>
              <small>{action(branch, status)}</small>
            </summary>
            {branch.milestones.length > 0 && (
              <p>Reached · {branch.milestones.map(redact).join(", ")}</p>
            )}
            {branch.steps
              .filter((s) => !restricted(s))
              .map((step) => (
                <div key={step.id}>
                  <b>{redact(step.id)}</b>
                  {step.attempts
                    .filter((a) => !restricted(a))
                    .map((attempt) => (
                      <div key={attempt.number}>
                        Attempt {attempt.number} · {attempt.status}
                        {attempt.error && (
                          <p role="alert">{redact(attempt.error)}</p>
                        )}
                        {attempt.outputs != null && (
                          <pre>{evidence(attempt.outputs)}</pre>
                        )}
                      </div>
                    ))}
                </div>
              ))}
          </details>
        ))}
    </section>
  );
}
