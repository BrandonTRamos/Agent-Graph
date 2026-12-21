import { useState } from "react";
import { attentionEntries } from "./Dashboard";
import { redact } from "./evidence";
import { capitalize } from "./presentation";
import type { Run } from "./service";

// What a screen reader is told about the open Run: its status, and each
// decision it waits for by a key that is new for every new decision.
function news(run: Run) {
  const decisions: Record<string, string> = {};
  for (const { decision } of attentionEntries([run]))
    if (decision)
      decisions[
        run.authorization?.pending?.id ??
          JSON.stringify([decision.stepId, decision.title])
      ] = redact(decision.title);
  if (run.loopPause) decisions[run.loopPause.id] = "Loop limit reached";
  return { status: run.status, decisions };
}

// The one live region of the open Run. Key it by Run: opening one is not
// news. Replay is silent, and what changed meanwhile is told on return.
export function Announcer({
  run,
  replaying,
}: {
  run: Run;
  replaying: boolean;
}) {
  const now = news(run);
  const [told, tell] = useState({ ...now, text: "", count: 0 });
  if (replaying) {
    if (told.text) tell({ ...told, text: "" });
  } else if (
    told.status !== now.status ||
    Object.keys(told.decisions).join() !== Object.keys(now.decisions).join()
  ) {
    const text = [
      ...(told.status !== now.status
        ? ["Status: " + capitalize(now.status)]
        : []),
      ...Object.entries(now.decisions)
        .filter(([id]) => !(id in told.decisions))
        .map(([, title]) => title),
    ].join(". ");
    tell({ ...now, text, count: told.count + 1 });
  }
  return (
    <div className="spoken" aria-live="polite">
      {told.text && <p key={told.count}>{told.text}</p>}
    </div>
  );
}
