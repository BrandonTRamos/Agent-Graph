import notifications from "../../local-api/notifications.json";
import type { Activity } from "./service";
export const labels = {
  trigger: "Trigger",
  reviewStarted: "Review started",
  reviewVerdict: "Review Verdict",
  reviewFinished: "Review finished",
  reviewerStarted: "Reviewer started",
  reviewerFinished: "Reviewer finished",
  resolutionStarted: "Resolution started",
  resolutionFinished: "Resolution finished",
  validationStarted: "Validation started",
  validationFinished: "Validation finished",
  integrationStarted: "Integration started",
  integrationPublishing: "Publishing integration",
  integrated: "Integrated",
  integrationPaused: "Integration paused",
  branchWorkspace: "Parallel Branch Workspace",
  parallelWorkspacesCleaned: "Parallel Workspaces cleaned",
  overridden: "Intervention",
  stalled: "No recent activity",
  thresholdExceeded: "Duration threshold reached",
  sessionStarted: "Agent turn started",
  sessionWaiting: "Waiting for a response",
  sessionAction: "Session action",
  sessionBusy: "Processing response",
  sessionFinished: "Session stopped",
  agentMessage: "Agent message",
  agentTool: "Tool request",
  agentTerminal: "Terminal",
  agentChanges: "Workspace changes",
  agentToolResult: "Tool result",
  agentResult: "Agent result",
  callSucceeded: "Subworkflow finished",
  loopEvaluated: "Loop evaluated",
  loopExtended: "Loop extended",
  approvalRequested: "Approval requested",
  approved: "Approved",
  rejected: "Rejected",
  workspaceCleaned: "Workspace cleaned",
  workspaceRecovered: "Workspace recovered",
  paused: "Run paused",
  resumed: "Run resumed",
  cancelled: "Run cancelled",
  retried: "Run retried",
  started: "Run started",
  branchStepStarted: "Parallel Branch Step started",
  branchStepSucceeded: "Parallel Branch Step finished",
  branchFailed: "Parallel Branch failed",
  branchCancelled: "Parallel Branch cancelled",
  branchSucceeded: "Parallel Branch finished",
  milestoneReached: "Milestone reached",
  stepFailed: "Step failed · recovery route selected",
  workspaceChanges: "Workspace changes",
  command: "Command output",
  githubProgress: "GitHub requirements updated",
  githubFinished: "GitHub operation finished",
  scriptFinished: "TypeScript finished",
  deploymentAbsent: "Deployment confirmed absent",
  deploymentChecking: "Checking deployment status",
  deploymentVerified: "Deployment verified",
  deploymentRequested: "Deployment requested",
  deploymentFailed: "Deployment failed",
  deploymentUnknown: "Deployment outcome unknown",
  commandOutput: "Command output",
  retryScheduled: "Retry scheduled",
  interventionRequired: "Human intervention required",
  verifyingWrite: "Checking remote outcome",
  writeConfirmed: "Remote write confirmed",
  reattachingSession: "Reconnecting to session",
  sessionReattached: "Session reconnected",
  operationRecovered: "Resuming read",
  operationFinished: "Operation finished",
  commandFinished: "Command finished",
  stepStarted: "Step started",
  stepSucceeded: "Step finished",
  routed: "Route selected",
  failed: "Step failed",
  succeeded: "Run succeeded",
};
export type ActivityKind = keyof typeof labels;
export const categories = notifications.categories;
export type Category = keyof typeof categories;

// First matching rule wins. null means the field must be present.
export function categoryOf(e: Activity): Category | undefined {
  for (const [key, fields] of notifications.rules) {
    if (typeof key !== "string" || typeof fields !== "object") continue;
    if (
      Object.entries(fields).every(([path, expected]) => {
        const actual = path
          .split(".")
          .reduce<unknown>(
            (value, part) =>
              value && typeof value === "object" && Object.hasOwn(value, part)
                ? (value as Record<string, unknown>)[part]
                : undefined,
            e,
          );
        return expected === null ? actual !== undefined : actual === expected;
      })
    )
      return key as Category;
  }
}

export function pausesRun(e: Activity) {
  return (
    [
      "approvalRequested",
      "paused",
      "integrationPaused",
      "deploymentUnknown",
      "interventionRequired",
    ].includes(e.kind) || e.outcome === "pause"
  );
}
