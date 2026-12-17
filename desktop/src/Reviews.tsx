import { CodeXml, ChevronRight } from "lucide-react";
import { redact, restricted } from "./evidence";
import { Time } from "./presentation";
import type { Activity } from "./service";

interface Session {
  start: Activity;
  latest: Activity;
  verdict?: string;
}
export function sessions(events: Activity[]) {
  const lanes = new Map<string, Session>();
  let head: string | undefined;
  for (const e of events) {
    if (restricted(e)) continue;
    if (e.kind === "reviewStarted" && e.head) {
      if (head !== e.head) {
        lanes.clear();
        head = e.head;
      }
      lanes.set(e.stepId, { start: e, latest: e });
    }
    const lane = lanes.get(e.stepId);
    if (
      !lane ||
      lane.start.attempt !== e.attempt ||
      (lane.start.iteration ?? 1) !== (e.iteration ?? 1) ||
      (e.head && e.head !== head)
    )
      continue;
    if (e.message) lane.latest = e;
    if (e.kind === "reviewVerdict") lane.verdict = e.verdict;
  }
  return [...lanes.values()];
}

export function Reviews({
  lanes,
  select,
}: {
  lanes: Session[];
  select: (step: string) => void;
}) {
  const first = lanes[0].start;
  const complete = lanes.filter((l) => l.verdict).length;
  return (
    <aside>
      <div className="identity">
        <h1>Parallel review</h1>
        <small>
          Commit {redact(first.head ?? "unavailable")} ·{" "}
          {redact(first.rule ?? "Rule unavailable")}
        </small>
      </div>
      <div className="content reviews">
        {lanes.map(({ start, latest, verdict }) => (
          <button
            key={start.stepId}
            aria-label={"Open " + start.stepId}
            onClick={() => select(start.stepId)}
          >
            <div className="row">
              <CodeXml />
              <b className="copy">{redact(start.stepId)}</b>
              {redact(verdict ?? "Pending")}
              <ChevronRight />
            </div>
            <small>{redact(start.specialty ?? "")}</small>
            <p>
              <Time at={latest.at} /> {redact(latest.message ?? latest.kind)}
            </p>
          </button>
        ))}
      </div>
      <div className="next">
        {complete} / {lanes.length} verdicts
        {first.rule === "Unanimous" && (
          <p>All reviewers must approve the same commit.</p>
        )}
      </div>
    </aside>
  );
}
