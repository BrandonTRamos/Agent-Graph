export default function state(s) {
  if (!s.pull) {
    return { status: "repair", pull: s.priorPull, reviewedHead: s.priorHead, url: s.priorUrl };
  }
  if (s.priorPull && s.priorPull !== s.pull) throw new Error("Pull request changed");
  if (s.status === "passed" && !s.checks.some(check =>
    check.name === "Agent Graph Linux" && check.status === "COMPLETED" &&
    check.conclusion === "SUCCESS" &&
    check.detailsUrl?.startsWith("https://github.com/BrandonTRamos/Agent-Graph/actions/runs/")
  )) throw new Error("Missing successful Agent Graph Linux CI for the reviewed commit");
  return { status: s.status, pull: s.pull, reviewedHead: s.head, url: s.url };
}
