// Only one publication route runs in an Iteration. Zero denotes a skipped Step.
export default function publishedPull({ opened, updated }: { opened: number; updated: number }) {
  if ((opened > 0) === (updated > 0)) throw new Error("Expected exactly one pull request");
  return { pull: opened || updated };
}
