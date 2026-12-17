# Control resource access separately for each step

An execution profile governs the resources and operations available to a step. This separates permission to manage a run from permission to perform work such as merging a pull request or deploying a release.

| Built-in profile | Intended access |
| --- | --- |
| Read-only | Inspect code and run permitted analysis. |
| Developer | Modify files, run tests, and commit changes. |
| Maintainer | Push branches and open or merge pull requests. |
| Deployment | Use deployment credentials and access infrastructure. |
| Full access | Unrestricted host access. |

Users can also define custom profiles. An unrestricted step could use credentials available on the host to deploy directly, outside the workflow's approval gates.

## Full access authorization

Full access requires explicit human authorization even for trusted workflows. By default, authorization covers one run. Only a human can choose to remember authorization for a specific workflow revision. Any execution-affecting change, including a change to a referenced dependency, requires fresh authorization. Agents cannot grant themselves full access.

## Enforcement

The execution host enforces each restricted profile through sandboxing and credential isolation, independently of agent instructions. It restricts filesystem and network access and exposes only authorized tools and credentials. If the host cannot enforce every required restriction, it blocks the step before execution. It never silently falls back to a less restrictive profile.
