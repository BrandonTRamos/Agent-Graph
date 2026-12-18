# Combine code reviews in one review step

Multi-Agent Review is a built-in step. It accepts a repository, base and head commit IDs, reviewer assignments written as a literal list in the step, and a review strategy. Later steps in the same workflow receive a combined verdict and attributed findings. Keeping the individual reviews makes disagreements inspectable and lets the fix agent trace a finding back to its evidence.

## Review strategies

| Strategy | How the review runs | How the decision is made |
| --- | --- | --- |
| Unanimous | Independent reviewers work in parallel. | Every required reviewer must approve. Any request for changes sends the findings to the fix path. |
| Specialized | Assign distinct responsibilities, such as correctness and security. | Require a verdict for each assigned area. The example uses unanimous approval across areas. |
| Adjudicated | Independent reviewers work in parallel. A third agent examines their findings and the diff. | The adjudicator explains which findings it accepts or dismisses and returns the combined verdict. Keep the original reports. |
| Sequential | A second reviewer reads the first report, checks it against the same diff, and critiques it. | Return the critique and both assessments. Apply the configured decision rule to unresolved disagreements. |

Specialization controls what reviewers examine. Sequential review controls when they start and which reports they see. These choices can be combined with a decision rule such as unanimity.

## Execution and routing

1. Pin the base and head for the round. Start each reviewer in a fresh, read-only session, including when the same provider implemented the change. Parallel reviewers receive the same diff without each other's findings.
2. Collect [validated outputs](0011-typed-inputs-and-outputs.md) with reviewer, revision, verdict, and findings. Each finding identifies its location, severity, and evidence. Keep a failed, missing, malformed, or stale response pending for [recovery](0018-step-failure-recovery.md). It counts as neither approval nor a request for changes.
3. Evaluate the required reports. Return the verdict, findings, and rationale. Approval advances to the review step's next step, subject to [human gates](0013-agent-run-permissions.md) and required GitHub checks and reviews.
4. A request for changes routes findings to the fix agent. Test the new commit and start a fresh round within the [loop limit](0006-declarative-workflow-graphs.md#loop-limits). Preserve earlier rounds for inspection. Never carry approval to a changed head.

## Example

In the [interactive mockup](../design/step-inspector.html), passing tests launch Codex and Claude Code on the same revision. Codex checks data isolation while Claude Code checks concurrency. The workflow waits for both verdicts. Claude Code approves first, then Codex requests a fix. The unanimous rule routes the finding to the fix agent. Opening the pull request requires approval in a new round.
