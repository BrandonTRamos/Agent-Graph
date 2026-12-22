import type { Activity, Run } from "./service";
import { evidence, hidden, redact } from "./evidence";
import { labels } from "./activity";
import { HumanData as Field, humanize, RawData } from "./HumanData";
import { Recovery, Time } from "./presentation";
import {
  judged,
  progress,
  verdict,
  type project,
  type Reviewer,
  type Round,
} from "./review";
import "./reviews.css";

type Projection = ReturnType<typeof project>;
// A reviewer of a recorded round, or one whose round has not started.
export type ReviewerRow = Reviewer &
  Pick<Projection["rows"][number], "timeline">;

const words = (value: unknown) =>
  hidden(value) ? "Restricted" : evidence(value);

export function RoundPicker({
  starts,
  start,
  choose,
}: {
  starts: Activity[];
  start: Activity;
  choose: (seq: number) => void;
}) {
  if (starts.length < 2) return null;
  return (
    <label>
      Review history{" "}
      <select
        value={start.seq}
        onChange={(e) => choose(Number(e.target.value))}
      >
        {starts.map((s, i) => (
          <option key={s.seq} value={s.seq}>
            Round {i + 1} · {(s.data as Round).head.slice(0, 7)} · Attempt{" "}
            {s.callPath?.at(-1)?.attempt ?? s.attempt}
          </option>
        ))}
      </select>
    </label>
  );
}

// The combined Review Round: each reviewer's current action or verdict.
export function ReviewRound({
  projection,
  number,
  open,
}: {
  projection: Projection;
  number: number;
  open: (reviewer: number) => void;
}) {
  const { round, rows, result, finished } = projection;
  const running = rows.filter((r) => progress(r, finished) === "Running");
  return (
    <div className="round">
      <div className="row">
        <h2 className="copy">
          {round.strategy.startsWith("sequential")
            ? "Sequential review"
            : "Parallel review"}
        </h2>
        <span className="count">
          {result
            ? verdict(result)
            : running.length
              ? running.length + " running"
              : "Pending"}
        </span>
      </div>
      <small title={round.base + " → " + round.head}>
        Commit {round.head.slice(0, 7)} · Round {number} · Read-only
      </small>
      {rows.map((r) => (
        <button
          key={r.id}
          className="review-card"
          onClick={() => open(r.index)}
        >
          <span className="row">
            <strong className="copy">{redact(r.id)}</strong>{" "}
            <span className={r.report?.verdict}>{progress(r, finished)} ›</span>
          </span>{" "}
          <small>
            {redact([r.area, r.provider, r.model, r.effort].join(" · "))}
          </small>{" "}
          <span className="review-action">
            {r.last && <Time at={r.last.at} />}{" "}
            {redact(
              r.report?.rationale ??
                r.error ??
                r.action ??
                (r.last ? labels[r.last.kind] : "Waiting to start"),
            )}
          </span>
        </button>
      ))}
      <ReviewRule projection={projection} />
    </div>
  );
}

export function ReviewRule({ projection }: { projection: Projection }) {
  const { round, rows, result, recovery, start } = projection;
  const judge = judged(round.reviewers);
  return (
    <div className="review-rule">
      <strong>
        {judge ? "Adjudicated" : "Unanimous"} ·{" "}
        {rows.filter((r) => r.report).length}/{round.reviewers.length} verdicts
      </strong>
      <p>
        {result
          ? redact(result.rationale)
          : judge
            ? "A third reviewer decides after both reports arrive."
            : "Both reviewers must approve the same commit."}
      </p>
      {!!start.callPath?.length && <Recovery value={recovery} />}
      {!recovery && rows.some((r) => r.error) && (
        <p>Review pending. Waiting for valid reports.</p>
      )}
    </div>
  );
}

export function Findings({
  row,
  finished,
}: {
  row: ReviewerRow;
  finished: boolean;
}) {
  const { report, error } = row;
  if (!report)
    return error ? (
      <>
        <p>The report failed, so this reviewer gave no verdict.</p>
        <p className="error">{words(error)}</p>
      </>
    ) : (
      <p>{finished ? "No verdict recorded." : "Verdict pending."}</p>
    );
  return (
    <div className="findings">
      <p className={report.verdict}>{verdict(report)}</p>
      <h3>Rationale</h3>
      <p>{words(report.rationale)}</p>
      {report.critique !== undefined && (
        <>
          <h3>Critique of the first report</h3>
          <p>{words(report.critique)}</p>
        </>
      )}
      <h3>Findings</h3>
      {!Array.isArray(report.findings) ? (
        <p>{hidden(report.findings) ? "Restricted" : "Unavailable"}</p>
      ) : report.findings.length ? (
        <ul>
          {report.findings.map((finding, i) => (
            <li key={i}>
              {hidden(finding) ? (
                "Restricted"
              ) : (
                <>
                  <strong>{humanize(words(finding.severity))}</strong> ·{" "}
                  <code>{words(finding.location)}</code>
                  <p>{words(finding.evidence)}</p>
                </>
              )}
            </li>
          ))}
        </ul>
      ) : (
        <p>No findings.</p>
      )}
      <RawData value={report} />
    </div>
  );
}

export function ReviewedChanges({ round }: { round?: Round }) {
  if (!round) return <p>Unavailable · The review has not started.</p>;
  return (
    <>
      <Field label="Repository" value={round.repository} />
      <Field label="Base" value={round.base} />
      <Field label="Commit" value={round.head} />
      <h3>Diff</h3>
      <pre>{words(round.diff)}</pre>
    </>
  );
}

export function ReviewerDetails({
  row,
  round,
  number,
  step,
  workspace,
}: {
  row: ReviewerRow;
  round?: Round;
  number: number;
  step: Run["steps"][number];
  workspace?: string;
}) {
  const { id, area, provider, model, effort } = row;
  return (
    <>
      <Field label="Reviewer" value={{ id, area, provider, model, effort }} />
      <Field label="Assignment prompt" value={row.prompt ?? "Unavailable"} />
      <Field label="Agent Session" value={row.session ?? "Unavailable"} />
      {round && (
        <>
          <Field label="Round" value={number} />
          <Field label="Commit" value={round.head} />
          <Field label="Base" value={round.base} />
        </>
      )}
      <Field label="Execution profile" value="Read-only" />
      <Field label="Step ID" value={step.id} />
      <Field label="Host" value={step.host} />
      <Field label="Workspace" value={workspace} />
    </>
  );
}
