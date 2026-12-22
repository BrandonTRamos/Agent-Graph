import { useState } from "react";
import type { Activity, Run } from "./service";
import { summarize } from "./words";

function same(a: unknown, b: unknown): boolean {
  if (Object.is(a, b)) return true;
  if (!a || !b || typeof a !== "object" || typeof b !== "object") return false;
  if (Array.isArray(a) !== Array.isArray(b)) return false;
  const keys = Object.keys(a);
  return (
    keys.length === Object.keys(b).length &&
    keys.every(
      (key) =>
        key in b &&
        same(
          (a as Record<string, unknown>)[key],
          (b as Record<string, unknown>)[key],
        ),
    )
  );
}

// Every Watch frame sends every Run anew. A Run that did not change keeps its
// words, and one that only moved on keeps its picture. Events are only ever
// appended, so their count tells whether any arrived.
export function useSummary(run: Run, events: Activity[]) {
  const read = (drawing?: Parameters<typeof summarize>[2]) => ({
    run,
    count: events.length,
    summary: summarize(run, events, drawing),
  });
  const [kept, keep] = useState(() => read());
  if (kept.count === events.length && same(kept.run, run)) return kept.summary;
  const next = read(kept.summary.drawing);
  keep(next);
  return next.summary;
}
