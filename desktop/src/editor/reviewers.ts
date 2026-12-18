// The reviewers of a Review Step. The service runs exactly two, or three
// for an adjudicated rule, where the third adjudicates; their IDs differ.

export const providers = [
  ["codex", "Codex"],
  ["claude", "Claude Code"],
  ["agy", "Antigravity"],
] as const;

type Reviewer = Record<string, unknown>;

const rows = (existing: unknown[]) =>
  existing.map((r) => (r && typeof r === "object" ? r : {}) as Reviewer);

export function reviewerCount(strategy: string) {
  return strategy === "adjudicated" || strategy === "sequentialAdjudicated"
    ? 3
    : 2;
}

// A reviewer on a provider the Review does not use yet, with a fresh ID.
export function newReviewer(existing: unknown[]) {
  const used = rows(existing);
  const provider =
    providers
      .map(([id]) => id)
      .find((id) => !used.some((r) => r.provider === id)) ?? "codex";
  const ids = new Set(used.map((r) => r.id));
  let id: string = provider;
  for (let n = 2; ids.has(id); n++) id = provider + "-" + n;
  return { id, area: "", provider, model: "", effort: "high" };
}

// The reviewers a rule needs: extra ones go, missing ones are added.
export function fitReviewers(existing: unknown[], strategy: string) {
  const fitted = existing.slice(0, reviewerCount(strategy));
  while (fitted.length < reviewerCount(strategy))
    fitted.push(newReviewer(fitted));
  return fitted;
}
