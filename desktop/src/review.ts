// Reconstruct a Review Round from its events. Pure, so the canvas, the
// inspector and the tests read the same verdicts. Rounds come from the
// visible event prefix only: the live snapshot may already hold the next
// verdict or a later Loop Iteration, which Replay must not show.
import { restricted, type Visibility } from "./evidence.ts";
import type { Session } from "./Session";
import type { Activity } from "./service";

export type Report = Visibility & {
  verdict: "approve" | "requestChanges";
  rationale: string;
  critique?: string;
  findings?: (Visibility & {
    severity: string;
    location: string;
    evidence: string;
  })[];
};
export type Reviewer = Visibility & {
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
export type Round = Visibility & {
  repository: string;
  strategy: string;
  head: string;
  base: string;
  diff: string;
  reviewers: Reviewer[];
};

export function reviews(stream: Activity[]) {
  return stream.filter(
    (e) =>
      e.kind === "reviewStarted" &&
      !restricted(e) &&
      e.data &&
      !restricted(e.data as Round),
  );
}

export function project(start: Activity, stream: Activity[]) {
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
      // The answered session stays inspectable, with nothing left to do.
      if (e.kind === "sessionAction" && reviewer.session)
        reviewer.session = { ...reviewer.session, actions: [] };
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
    return [{ ...reviewer, index: i, report, timeline, last, action }];
  });
  return {
    start,
    round,
    rows,
    finished: events.some((e) => e.kind === "reviewFinished"),
    recovery: events.find((e) => e.recovery)?.recovery,
    // The service scheduled another Attempt; a failure without one is final.
    retry: events.some(
      (e) => e.kind === "retryScheduled" && e.recovery?.retryAt != null,
    ),
    result: result && !restricted(result) ? result : undefined,
  };
}

// The third reviewer of an adjudicated round decides.
export const judged = (reviewers: unknown) =>
  Array.isArray(reviewers) && reviewers.length === 3;

export function verdict(report?: { verdict?: string }) {
  return report?.verdict === "approve"
    ? "Approved"
    : report?.verdict === "requestChanges"
      ? "Changes requested"
      : "Pending";
}

// A reviewer's state in words: its verdict once it exists, never before.
export function progress(
  row: { report?: { verdict?: string }; error?: string; timeline: unknown[] },
  finished: boolean,
) {
  if (row.report) return verdict(row.report);
  if (finished) return "No verdict";
  // A reviewer whose report failed waits for its retry.
  return row.timeline.length && !row.error ? "Running" : "Pending";
}
