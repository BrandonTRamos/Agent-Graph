import { useState } from "react";
import type { Activity, Run } from "./service";
import { SessionControls } from "./Session";
import { evidence, redact } from "./evidence";
import { Recovery, Time } from "./presentation";
import { progress, project, reviews, verdict, type Round } from "./review";
import "./reviews.css";

// The combined Review Round, or one reviewer's session and evidence. A
// reviewer card on the canvas chooses the reviewer through `reviewer`.
export function ReviewRound({
  stream,
  run,
  live,
  reviewer,
  onReviewer,
}: {
  stream: Activity[];
  run: Run;
  live: boolean;
  reviewer?: number;
  onReviewer?: (index?: number) => void;
}) {
  const starts = reviews(stream);
  const [selected, select] = useState<number>();
  const [name, setName] = useState<number>();
  const chosen = onReviewer ? reviewer : name;
  const inspect = onReviewer ?? setName;
  const [tab, show] = useState("Timeline");
  const start = starts.find((e) => e.seq === selected) ?? starts.at(-1)!;
  const projection = project(start, stream);
  const { round, rows, result, recovery } = projection;
  const running = rows.filter(
    (r) => progress(r, projection.finished) === "Running",
  ).length;
  const row = rows.find((r) => r.index === chosen);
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
        <span className="count">
          {row
            ? progress(row, projection.finished)
            : result
              ? verdict(result)
              : running
                ? running + " running"
                : "Waiting"}
        </span>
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
              inspect(r.index);
              show("Timeline");
            }}
          >
            <span className="row">
              <strong className="copy">{redact(r.id)}</strong>
              <span className={r.report?.verdict}>
                {progress(r, projection.finished)} ›
              </span>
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
