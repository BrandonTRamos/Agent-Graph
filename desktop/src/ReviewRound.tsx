import { useState } from "react";
import type { Activity, Run } from "./service";
import { type Session, SessionControls } from "./Session";
import { evidence, redact, restricted, type Visibility } from "./evidence";
import { Recovery, Time } from "./presentation";
import "./reviews.css";

type Report = Visibility & {
  verdict: "approve" | "requestChanges";
  rationale: string;
};
type Reviewer = Visibility & {
  id: string;
  area: string;
  provider: string;
  model: string;
  effort: string;
  prompt?: string;
  session?: Session;
  report?: Report;
  error?: string;
};
type Round = Visibility & {
  repository: string;
  strategy: string;
  head: string;
  base: string;
  diff: string;
  reviewers: Reviewer[];
};

// Reconstruct from this Attempt's visible event prefix only. The live
// snapshot may already contain the next verdict or a later Loop Iteration.
export function reviews(stream: Activity[]) {
  return stream.filter(
    (e) =>
      e.kind === "reviewStarted" &&
      !restricted(e) &&
      e.data &&
      !restricted(e.data as Round),
  );
}
function project(start: Activity, stream: Activity[]) {
  const round = start.data as Round;
  const path = JSON.stringify(start.callPath);
  const events = stream.filter(
    (e) =>
      e.seq > start.seq &&
      e.attempt === start.attempt &&
      e.stepId === start.stepId &&
      !restricted(e) &&
      JSON.stringify(e.callPath) === path,
  );
  const result = events.find((e) => e.kind === "reviewFinished")?.result as
    Report | undefined;
  const rows = round.reviewers.flatMap((row, i) => {
    if (restricted(row)) return [];
    const reviewer = { ...row };
    const timeline = events.filter((e) => e.reviewerIndex === i);
    for (const e of timeline) {
      if (!e.data || restricted(e.data as Visibility)) continue;
      if (e.kind === "reviewerStarted" || e.kind === "reviewerFinished")
        Object.assign(reviewer, e.data);
      if (["sessionBusy", "sessionStarted", "sessionWaiting"].includes(e.kind))
        reviewer.session = e.data as Session;
      if (e.kind === "sessionAction") reviewer.session = undefined;
    }
    const last = timeline.at(-1);
    const detail = last?.data as
      | (Visibility & { text?: string; command?: string; request?: string })
      | undefined;
    const action =
      detail && !restricted(detail)
        ? (detail.text ?? detail.command ?? detail.request)
        : undefined;
    const report =
      reviewer.report && !restricted(reviewer.report)
        ? reviewer.report
        : undefined;
    return [{ ...reviewer, report, timeline, last, action }];
  });
  return {
    round,
    rows,
    recovery: events.find((e) => e.recovery)?.recovery,
    result: result && !restricted(result) ? result : undefined,
  };
}
function verdict(report?: Report) {
  return report?.verdict === "approve"
    ? "Approved"
    : report?.verdict === "requestChanges"
      ? "Changes requested"
      : "Pending";
}
export function ReviewGraph({ stream }: { stream: Activity[] }) {
  const start = reviews(stream).at(-1);
  if (!start) return null;
  const { rows } = project(start, stream);
  return (
    <div className="review-graph" aria-label="Reviewers">
      {rows.map((row) => (
        <div key={row.id}>
          <strong>{redact(row.id)}</strong>
          <small>{redact(row.area)}</small>
          <small>{verdict(row.report)}</small>
        </div>
      ))}
    </div>
  );
}

export function ReviewRound({
  stream,
  run,
  live,
}: {
  stream: Activity[];
  run: Run;
  live: boolean;
}) {
  const starts = reviews(stream);
  const [selected, select] = useState<number>();
  const [name, inspect] = useState<string>();
  const [tab, show] = useState("Timeline");
  const start = starts.find((e) => e.seq === selected) ?? starts.at(-1)!;
  const { round, rows, result, recovery } = project(start, stream);
  const row = rows.find((r) => r.id === name);
  const count = rows.filter((r) => r.report).length;
  const judge = round.reviewers.length === 3;
  const sequential = round.strategy.startsWith("sequential");
  return (
    <div className="content round">
      {starts.length > 1 && (
        <label>
          Review history{" "}
          <select
            value={start.seq}
            onChange={(e) => {
              select(Number(e.target.value));
              inspect(undefined);
            }}
          >
            {starts.map((s, i) => (
              <option key={s.seq} value={s.seq}>
                Round {i + 1} · {(s.data as Round).head.slice(0, 7)} · Attempt{" "}
                {s.callPath?.at(-1)?.attempt ?? s.attempt}
              </option>
            ))}
          </select>
        </label>
      )}
      {row && (
        <button
          className="back"
          aria-label={judge ? "All reviews" : "Both reviews"}
          onClick={() => inspect(undefined)}
        >
          ← {judge ? "All reviews" : "Both reviews"}
        </button>
      )}
      <div className="row">
        <h2 className="copy">
          {row
            ? redact(row.id)
            : sequential
              ? "Sequential review"
              : "Parallel review"}
        </h2>
        <span className="count">{verdict(row ? row.report : result)}</span>
      </div>
      <small title={round.base + " → " + round.head}>
        Commit {round.head.slice(0, 7)} · Round {starts.indexOf(start) + 1} ·
        Read-only
      </small>
      {row ? (
        <>
          <div className="row review-tabs">
            {["Timeline", "Prompt", "Diff", "Findings"].map((t) => (
              <button
                className="btn"
                key={t}
                aria-pressed={t === tab}
                onClick={() => show(t)}
              >
                {t}
              </button>
            ))}
          </div>
          {tab === "Timeline" && (
            <>
              {row.timeline.map((e) => (
                <article key={e.seq}>
                  <Time at={e.at} /> · {e.kind}
                  <pre>{evidence(e.data)}</pre>
                </article>
              ))}
              {!row.timeline.length && (
                <p>
                  {row.report
                    ? "Retained from an earlier Attempt."
                    : "Waiting to start."}
                </p>
              )}
              {live &&
                !row.report &&
                !row.error &&
                row.session &&
                row.session.actions.length > 0 &&
                start === starts.at(-1) &&
                ["running", "paused"].includes(run.status) && (
                  <SessionControls
                    key={row.session.turn}
                    id={run.id}
                    session={row.session}
                  />
                )}
            </>
          )}
          {tab === "Prompt" && <pre>{evidence(row.prompt)}</pre>}
          {tab === "Diff" && (
            <pre>
              {redact(round.repository)}
              {"\n"}
              {round.base} → {round.head}
              {"\n"}
              {evidence(round.diff)}
            </pre>
          )}
          {tab === "Findings" && (
            <pre>{evidence(row.report ?? row.error ?? "Verdict pending")}</pre>
          )}
        </>
      ) : (
        rows.map((r) => (
          <button
            key={r.id}
            aria-label={"Inspect " + redact(r.id)}
            className="review-card"
            onClick={() => {
              select(start.seq);
              inspect(r.id);
              show("Timeline");
            }}
          >
            <span className="row">
              <strong className="copy">{redact(r.id)}</strong>
              <span className={r.report?.verdict}>{verdict(r.report)} ›</span>
            </span>
            <small>
              {redact([r.area, r.provider, r.model, r.effort].join(" · "))}
            </small>
            <span className="review-action">
              {r.last && <Time at={r.last.at} />}{" "}
              {redact(
                r.report?.rationale ??
                  r.error ??
                  r.action ??
                  r.last?.kind ??
                  "Waiting to start",
              )}
            </span>
          </button>
        ))
      )}
      <div className="review-rule">
        <strong>
          {judge ? "Adjudicated" : "Unanimous"} · {count}/
          {round.reviewers.length} verdicts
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
    </div>
  );
}
