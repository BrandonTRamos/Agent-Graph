# Apply the same execution rules to every trigger

A workflow can have multiple triggers, each with its own event filters and mappings from event data to workflow inputs. Every trigger requests a run through the same permission and approval checks, so automation cannot bypass controls that apply to manual starts.

| Trigger | Source |
| --- | --- |
| Manual | A user starts a run from desktop or mobile. |
| Agent | An agent requests a run through MCP. |
| Scheduled | A cron expression or recurring schedule becomes due. |
| GitHub event | An issue, label, pull request, push, or CI event matches a filter. |
| Webhook | An external service sends a matching request. |
| Workflow event | Another workflow completes or fails. |

## Overlapping runs

A workflow can group run requests by input values, such as repository and issue number. Its overlap policy applies within each group, allowing work on different issues to proceed independently.

| Policy | Behavior when a matching run is active |
| --- | --- |
| Parallel | Start the new run immediately. |
| Queue | Wait for the active run to finish. |
| Skip | Ignore the new request. |
| Replace | Start the latest request only after safely cancelling the previous run. |
