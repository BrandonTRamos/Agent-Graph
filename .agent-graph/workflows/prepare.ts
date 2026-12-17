export default function prepare({ checkout }: { checkout: string }) {
  const [base, branch] = checkout.trim().split("\n");
  if (!/^[a-f0-9]{40}$/.test(base) || !/^agent-graph\/run-[\w-]+$/.test(branch)) {
    throw new Error("Start with an isolated Workspace from the updated main branch");
  }
  return { base, branch, target: "main" };
}
