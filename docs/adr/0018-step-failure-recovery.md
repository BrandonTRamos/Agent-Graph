# Choose recovery actions by failure type

Each step can configure retry limits, delays, and fallback branches by failure type. This lets a workflow recover from temporary problems without repeating an operation that may already have succeeded.

| Failure | Recovery action |
| --- | --- |
| Network error | Retry with exponential backoff when safe. |
| Provider rate limit | Wait for the provider's limit to reset. |
| Invalid agent output | Ask the agent to correct its output. |
| Failed tests | Route the results to a designated fix step. |
| Authentication failure | Pause for human intervention. |

Before repeating an operation with uncertain side effects, the coordinator must verify the previous attempt's outcome. For example, if a deployment request times out, check the deployment status before issuing another request. If the outcome remains unknown, do not retry automatically.
