# Invoke a workflow as a single step

> **Superseded** by [ADR 0025](0025-one-file-per-workflow.md). A workflow no longer calls another workflow.

A parent workflow can invoke a global or project workflow as a step with defined inputs and outputs. The subworkflow controls its own branches, loops, and parallel work, while the parent uses its outputs to decide what happens next. This lets workflows share a review loop or deployment process without copying its graph.

Validation rejects direct and indirect circular workflow references before execution. A graph can still use an explicit loop to invoke the same subworkflow repeatedly.
