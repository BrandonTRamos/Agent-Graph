import { evidence, redact, restricted } from "./evidence";
import { Status } from "./presentation";
import type { Visibility } from "./evidence";
import type { Step, Run } from "./service";
import "./parallel.css";

export interface BranchWorkspace extends Visibility {
  branch: string;
  path: string;
  cleaned?: boolean;
}
interface Branch extends Visibility {
  workspace?: BranchWorkspace;
  id: string;
  status:
    "ready" | "blocked" | "running" | "succeeded" | "failed" | "cancelled";
  current: number;
  milestones: string[];
  waitingFor: { branchId: string; milestone: string }[];
  steps: Step[];
}

export interface Batch extends Visibility {
  integration?: Visibility & {
    workspace?: BranchWorkspace;
    status: string;
    attempts?: number;
    head?: string;
    error?: string;
    validation?: unknown;
  };
  concurrency: number;
  branches: Branch[];
  // Replay could not learn every path from the definition and the Run's
  // inputs: its counts have no total.
  partial?: boolean;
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
  open,
}: {
  batch: Batch;
  status: Run["status"];
  // A path card on the canvas opens its branch.
  open?: string;
}) {
  const join = batch.integration;
  return (
    <section className="branch-list" aria-label="Parallel Branches">
      <div className="row">
        <h3 className="copy">Parallel Branches</h3>
        <small>{capacity(batch)}</small>
      </div>
      {join && !restricted(join) && (
        <div className="integration">
          <strong>Integration · {redact(join.status)}</strong>
          {join.workspace && !restricted(join.workspace) && (
            <p>
              {redact(join.workspace.branch)} ·{" "}
              {join.workspace.cleaned ? "Cleaned" : redact(join.workspace.path)}
            </p>
          )}
          {join.attempts != null && (
            <small>Resolution attempts · {join.attempts}</small>
          )}
          {join.error && <p className="error">{redact(join.error)}</p>}
          {join.head && (
            <p>
              Candidate · <code>{redact(join.head)}</code>
            </p>
          )}
          {join.validation != null && (
            <details>
              <summary>Validation result</summary>
              <pre>{evidence(join.validation)}</pre>
            </details>
          )}
        </div>
      )}
      {batch.branches
        .filter((b) => !restricted(b))
        .map((branch) => (
          <details key={branch.id} open={branch.id === open || undefined}>
            <summary>
              <Status value={branch.status} />
              <b>{redact(branch.id)}</b>
              <small>{action(branch, status)}</small>
              {branch.workspace && !restricted(branch.workspace) && (
                <small>
                  {redact(branch.workspace.branch)} ·{" "}
                  {branch.workspace.cleaned
                    ? "Cleaned"
                    : redact(branch.workspace.path)}
                </small>
              )}
              {branch.milestones.length > 0 && (
                <small>
                  Reached · {branch.milestones.map(redact).join(", ")}
                </small>
              )}
            </summary>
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
                          <p className="error">{redact(attempt.error)}</p>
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
