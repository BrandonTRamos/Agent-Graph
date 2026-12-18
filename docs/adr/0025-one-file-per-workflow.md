# Keep each workflow in one file

A workflow is one file. It never calls another workflow. Work that repeats lives in a [loop](0006-declarative-workflow-graphs.md) whose steps sit inside the loop step, and work that fans out lives in [parallel paths](0017-dynamic-parallelism.md) of data, wait and agent steps. A TypeScript step can hold its source in the file as well. This supersedes ADR 0010, which let one workflow call another.

Calling other files made a workflow hard to read. The delivery was split across a root file, a pass file and four scripts, and following one pass meant opening all of them. Each call also needed its own input and output contract, cycle checks, trust review at every pass and a per-call snapshot. Keeping the whole graph in one file lets a reader, a reviewer and the approval diff see every step at once.

## Loops

A pass runs the loop's steps from the first one and follows their routes. A step that routes back to the loop, directly or through a recovery fallback, asks for another pass. A pass that ends any other way leaves the loop. The loop has no stop condition of its own, so the decision to repeat is visible on the step that makes it.

Steps in the loop see everything before the loop, earlier steps of the same pass, and `loop.previous` for the pass before. Steps after the loop read the final pass. Loop limits, extensions and the fallback route work as before.

## Consequences

- Sharing a review or delivery process means copying its steps. Reuse is by example, not by reference.
- Parallel paths can no longer run commands, GitHub steps or reviews through a call. A process that needs them runs them before or after the parallel step.
- One approval covers the whole file. A gate or full access request inside a loop still asks on every pass that reaches it.
- A file that still calls another workflow fails validation and names the step to inline. A file that calls none keeps its execution revision, so its approval carries over.
- When the service loads its state, it fails each unfinished run that calls another workflow, drops that run's queued work and keeps its events and evidence for inspection. Start a new run instead.
