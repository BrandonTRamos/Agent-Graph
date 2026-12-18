# Agent Graph screen gallery

Follow **Issue to PR** from the dashboard to the editor and into run **#184**. The screenshots show simulated data from three standalone HTML mockups. Open the linked files locally to explore them. Changes stay in the current page until reload.

[Dashboard](#dashboard) · [Workflow editor](#workflow-editor) · [Real canvas](#the-real-canvas-beside-the-mockup) · [Step inspector](#step-inspector) · [Narrow screens](#narrow-screens) · [Screen inventory](#screen-inventory)

## Dashboard

The [dashboard mockup](dashboard.html) puts pending decisions above running work. The expanded **Prevent duplicate exports** row shows two reviewers working at once. Select a reviewer for its session, or open **Inspect run** for the combined status. The sidebar filters by project.

![Desktop dashboard with a deployment approval, an agent question, three active runs, and recent results](screenshots/dashboard-wide.png)

## Workflow editor

In the [editor mockup](workflow-editor.html), passing tests start Codex and Claude Code in parallel. Select a step to edit its provider, model, prompt, or permissions. The dashed return path sends requested changes back to implementation. Select **Fix · 5×** to inspect the [loop limit](../adr/0006-declarative-workflow-graphs.md#loop-limits).

![Workflow editor with a step library, two parallel review branches, a fix loop, and the Codex settings panel](screenshots/workflow-editor-wide.png)

### The real canvas beside the mockup

The [fixture](workflow-editor.workflow.json) encodes the mockup's story as a real Workflow that passes `--check-workflow`. The screenshots below come from the desktop editor's own canvas code, rendered from that file in a browser with the service replaced by a stub. They are not drawn by hand. The left column is the mockup, the right column is the editor, with the Codex reviewer selected in both.

| Mockup | Editor |
| --- | --- |
| ![Mockup editor with the Codex review selected](screenshots/workflow-editor.png) | ![Editor canvas rendered from the fixture at 712 pixels wide with the Codex reviewer selected](screenshots/workflow-editor-canvas-narrow.png) |
| ![Wide mockup editor with the step library](screenshots/workflow-editor-wide.png) | ![Editor canvas rendered from the fixture at 1120 pixels wide with the step library and reviewer inspector](screenshots/workflow-editor-canvas.png) |

The editor deliberately leaves out the mockup's drag grips, **Drag to arrange** hint and arrange button, because cards are laid out automatically and do not move. The library has no **Human approval** or **Subworkflow** kind, because the Workflow format has neither. The editor screenshots are at 1x; the mockup screenshots are at 2x.

Other Workflows drawn by the same canvas:

| Delivery Workflow | Issue to PR example |
| --- | --- |
| ![The repository's delivery Workflow in one column with a single Fix · 4× return path](screenshots/canvas-implement-feature-full.png) | ![The issue-to-pr example with its Fix loop](screenshots/canvas-issue-to-pr.png) |

![The parallel example: a For each card above stacked cards for the Steps that run once per ticket](screenshots/canvas-parallel.png)

![The delivery Workflow as it opens in the editor, at 100% and aligned to the top](screenshots/canvas-implement-feature.png)

To regenerate these screenshots, install Firefox and run `node scripts/canvas_screenshots.mjs` from the repository root. Add `--all` for every example. `node scripts/canvas_interactions.mjs` drives selection, adding, connecting, deleting, undo, redo, validation and save in the same preview page. `node --test desktop/test/*.test.ts` checks that cards never overlap, lines never cross a card, only conditional forward routes carry labels and every title fits. To browse any Workflow in the preview, run `npm --prefix desktop exec vite -- --open /preview.html`.

## Step inspector

The [inspector mockup](step-inspector.html) starts with two independent, read-only sessions on commit `e862f10`. Codex checks data isolation while Claude Code checks concurrency. The [review strategy](../adr/0024-multi-agent-review.md) requires both to approve.

![Parallel review with separate activity summaries for Codex and Claude Code and zero of two verdicts received](screenshots/step-inspector.png)

### Inspect one reviewer

Select **Codex** to see the timestamped activity and diff while the graph keeps Claude Code in view. **Data**, **Changes**, and **Details** expose the prompt, outputs, files, and session context. **Both reviews** returns to the combined view.

![Codex activity timeline with the changed lines in the export handler and the current isolation check](screenshots/step-activity.png)

### Replay a failure

Select **Replay** to revisit the first failed test. The assertion expected one export job and received two. The routing decision explains why the workflow returned to implementation. Advance the timeline to see the fix and the passing second test.

![Replay paused on the failed concurrency assertion, with the review steps still waiting](screenshots/replay.png)

### Resolve a split decision

From **Live**, select **Next verdict** twice, then **Evaluate**. Claude Code approves the concurrency fix, but Codex finds a missing user ID. The pull request remains blocked while the workflow routes the finding back to implementation.

![Review panel showing one approval and one change request, with the pull request blocked](screenshots/verdict.png)

### The real Run view beside the mockup

Live and Replay draw a Run on the editor's canvas: the same cards, lines and Loop tag, with each card's state added. The screenshots below come from the desktop app's own code, rendered in the preview page from a recorded Run of the fixture's story ([desktop/test/runs.ts](../../desktop/test/runs.ts)) with the service replaced by a stub.

| Mockup | Run view |
| --- | --- |
| ![Mockup of both reviewers running with zero of two verdicts](screenshots/step-inspector.png) | ![Run view with both reviewer cards running, the decision card waiting at 0 of 2 and the inspector listing both running sessions](screenshots/run-review-running.png) |
| ![Mockup of one approval and one change request](screenshots/verdict.png) | ![Run view of pass 1 with Codex requesting changes, Claude approving and the decision card returning to Fix](screenshots/run-split-verdict.png) |

The Loop tag counts the passes run against the limit and, when an earlier pass is shown, names it: here `Fix · 2/5 · Pass 1`. It opens the pass picker, where **Latest** returns to following the newest pass. Pass 1 routed back, so its return line is highlighted; the body cards show that pass only.

![Run view with the Fix tag selected on pass 1, the return line highlighted and the pass picker showing pass 1 routed back and pass 2 running](screenshots/run-looped-back.png)

Replay draws the same picture at the chosen event. Here Claude has approved and Codex is still running, so the decision card counts 1 of 2 and nothing from later events shows.

![Replay stopped after Claude's verdict, with Codex still running and the decision at 1 of 2](screenshots/run-replay.png)

The desktop app itself, in WebKitGTK, at the mockup's wide size (712 × 679) and at the narrowest window it allows (620 pixels, against the mockup's 390). Wide, the graph keeps the width it needs to read beside the inspector; narrow, the inspector stacks under the graph as in the mockup's narrow layout. The zoom and slide tools sit in a strip the graph never enters.

| Mockup | Desktop app |
| --- | --- |
| ![Mockup of both reviewers running with zero of two verdicts](screenshots/step-inspector.png) | ![Desktop Run view at 712 pixels with the whole graph beside the reviewer inspector](screenshots/run-native-wide.png) |
| ![Narrow inspector with both reviewers above the activity details](screenshots/step-inspector-narrow.png) | ![Desktop Run view at 620 pixels with the inspector stacked under the graph](screenshots/run-native-narrow.png) |

The Run view differs from the mockup on purpose in a few places. The cards keep the editor's layout, start pill, route labels and Loop tag, so a Run reads like its Workflow. The mockup's **Pass 1 failed** chip is left out, because each card shows only the selected pass. Running cards say **Running** rather than a ticking duration. Reviewer cards tell their state in words, without a status mark.

## Narrow screens

These are 390-pixel-wide browser views of the mockups. The [planned iPhone client](../adr/0021-shared-client-interface.md#iphone-experience) prioritizes monitoring, approvals, and intervention.

| Dashboard | Parallel review |
| --- | --- |
| ![Narrow dashboard with pending actions and expanded reviewer activity](screenshots/dashboard-narrow.png) | ![Narrow inspector with both reviewers above the activity details](screenshots/step-inspector-narrow.png) |

## Screen inventory

The three interactive studies above cover the main workflow. The dashboard also contains sample views for **Inbox**, **Runs**, **Workflows**, and **Agents**. The remaining screen ideas below are proposals. Their placement and release timing are open.

| Area | Proposed views |
| --- | --- |
| Projects and workspaces | Project overview, repository settings, branches, worktrees, and cleanup |
| Workflow authoring | Workflow library, reusable prompts, version history, approval diffs, triggers, and schedules |
| Run monitoring | Run history, human decisions, agent conversations, and interactive terminal |
| Code review | Reviewer comparison, findings, Git diffs, and conflict resolution |
| Analytics | Run duration, success rates, agent usage, and bottlenecks |
| Settings | Providers, models, permissions, hosts, paired devices, credentials, integrations, notifications, appearance, and shortcuts |

### Earlier inspector design

The [original single-reviewer revision](https://github.com/BrandonTRamos/Agent-Graph/blob/60b16034d35d43b87bd72521221d17d44b231df5/docs/design/step-inspector.html) showed only Codex. The current inspector adds the parallel branches and combined decision while preserving the individual timeline.

![Original inspector with a single Codex review between tests and opening a pull request](screenshots/single-review.png)
