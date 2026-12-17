# Declare control flow in the graph and use TypeScript within steps

The workflow graph explicitly defines steps, connections, conditions, loops, and parallel branches so all editors can inspect and modify control flow without executing user code. Agent Graph validates the graph before starting a run. Steps can use TypeScript for custom computations, transformations, and integrations, with their results available to graph conditions.

## Loop limits

Every loop has a configurable maximum of five iterations by default. If the loop would start another iteration beyond its limit, the coordinator pauses the run for human intervention by default. The workflow author can instead configure the loop to fail the run or follow a designated fallback branch. A loop that finishes normally on its final allowed iteration takes its normal exit.
