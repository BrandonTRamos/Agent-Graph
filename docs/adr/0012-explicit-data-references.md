# Reference workflow inputs and earlier step outputs explicitly

Step configuration and prompts can reference workflow inputs and available outputs from any earlier step, including steps several connections upstream. For example, a fix prompt can combine `{{ inputs.issueNumber }}` with `{{ steps.review.outputs.findings }}`. The visual editor provides a variable picker, autocomplete, type information, and validation for the same expressions that people and agents can write directly.

Before execution, validation rejects a reference if any path to its use can leave the value missing, unless an explicit fallback supplies a compatible value or a condition guarantees availability at the point of use. For example, `{{ steps.securityReview.outputs.findings ?? [] }}` supplies an empty list when the security review is skipped.

## Loop history

Each loop retains the outputs of every iteration so a workflow can compare results across passes. For a review step inside a loop, the following references have distinct meanings.

- `steps.review.outputs` reads the current iteration's review. If the review was skipped, its outputs are missing even if an earlier iteration produced them.
- `loop.previous.review.outputs` reads the immediately preceding iteration's review. On the first iteration, this reference requires a guard or fallback.
- `loop.history` contains all completed iterations in order, including their step outputs. It starts empty.
- `loop.index` identifies the current iteration by number.
