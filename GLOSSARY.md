# Agent Graph

Agent Graph coordinates coding agents and automation across software development, review, and delivery.

## Language

**Workflow**:
A graph of **Steps** and the rules that determine which **Steps** come next, including when to repeat them.
_Avoid_: Flow

**Global Workflow**:
A **Workflow** reusable across projects. Each project can supply its own inputs and configuration.

**Project Workflow**:
A **Workflow** defined in a project's repository for use within that project.

**Subworkflow**:
A **Workflow** invoked as one **Step** of a parent **Workflow**. It accepts defined inputs and returns defined outputs to the parent.

**Trigger**:
A rule that requests a **Run** when a matching event occurs. It can filter events and map their data to **Workflow** inputs.

**Overlap Policy**:
The rule that determines how a **Workflow** handles a new run request while a matching **Run** is active.

**Run**:
One execution of a **Workflow** or the built-in **Wait sample**. Starting the same **Workflow** twice creates two separate **Runs**.

**Workspace**:
The working copy of a project's files that **Steps** use during a **Run**.

**Run Snapshot**:
An immutable copy of the **Workflow** and all referenced **Subworkflows** at every nesting level, including their **Prompts** and custom scripts, captured when a **Run** starts.

**Intervention**:
A recorded decision that changes how a paused **Run** proceeds or ends. It applies only to that **Run** and leaves its **Run Snapshot** intact.

**Trust Level**:
The rule that determines when a **Workflow** requires human approval to start.

**Human Approval Gate**:
A checkpoint that requires a person's explicit approval before a **Run** may proceed with the protected action.

**Step**:
A unit of work in a **Workflow**, such as implementing a change, reviewing code, running a build, or deploying a release.
_Avoid_: Node, stage

**Execution Profile**:
The set of resources a **Step** may access and actions it may perform on a **Host**.

**Agent Step**:
A **Step** that assigns work to an agent using a **Prompt**.

**Command Step**:
A **Step** that runs a command or script directly on a **Host** and makes the result available to later **Steps**.

**GitHub Step**:
A **Step** that performs a specified GitHub operation directly, such as opening a pull request or waiting for checks.

**Agent Provider**:
The tool that runs an **Agent Step** using a selected model. Two providers can offer the same model.

**Agent Session**:
A conversation maintained by an **Agent Provider**. An **Agent Step** can start a new conversation or resume one from an earlier **Agent Step**.

**Prompt**:
The instructions for an **Agent Step**. Several **Agent Steps** can share a single **Prompt** across **Workflows**.

**Loop**:
A part of a **Workflow** that can repeat a group of **Steps** within one **Run**.

**Iteration**:
One pass through a **Loop**, with its own **Step** outputs.

**Attempt**:
One execution of a **Step**. Retrying the same **Step** creates another **Attempt** within the same **Iteration** when inside a **Loop**.

**Parallel Branch**:
An execution path within a **Run** that can proceed alongside other paths. A **Workflow** can create one such path for each item in a collection.

**Review Round**:
One assessment of a specific commit by the reviewers in a **Subworkflow**. A fix that changes the commit starts a new round.

**Review Verdict**:
An assessment that approves a commit or requests changes. A **Review Round** keeps each reviewer's verdict alongside the combined verdict.

**Dependency**:
A prerequisite that ties the start of one **Parallel Branch** to a specific milestone in another, such as a merged pull request or a verified deployment.

**Host**:
A machine capable of running **Workflows** independently. A device used only to monitor or control **Runs** is a client.

**Coordinator**:
The **Host** responsible for tracking one **Run** and deciding which **Steps** execute next. It can execute **Steps** itself or assign them to other **Hosts**.

**Wait sample**:
A built-in two-Step demonstration exposed as `start` or `startProject`. It waits, then reports completion. The wire format keeps its duration in `seconds`. It requires no saved file or import and grants no Workflow authority.

**Wait Step**:
A **Step** that waits for a duration before returning data.

**Data Step**:
A **Step** that returns a typed result from literals and references.

**Parallel Step**:
A **Step** that schedules **Parallel Branches** and joins their results.

**Loop Step**:
A **Step** that repeats a group of **Steps** as a **Loop**. The group is either its **Loop Body** or a **Subworkflow** it calls.

**Loop Body**:
The **Steps** a **Loop Step** holds inline in the same **Workflow** file. They share the file's **Step** IDs and data. A route back to the **Loop Step** ends the **Iteration** and requests another. Any other ending leaves the **Loop**, and later **Steps** read the outputs of the final **Iteration**.

**Deployment Step**:
A **Step** that uses an approved deployment broker or verifies a deployment.

**TypeScript Step**:
A **Step** that runs a frozen TypeScript module with typed inputs.

**Review Step**:
A **Step** that evaluates a pinned candidate with independent reviewers.
