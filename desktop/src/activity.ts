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
export const categories = {
  decisions: "Decisions",
  questions: "Questions",
  completed: "Completion",
  failures: "Failures",
  deployments: "Deployments",
  rates: "Rate limits",
  auth: "Authentication",
  stalls: "Stalls",
  thresholds: "Thresholds",
};
export type Category = keyof typeof categories;
const kinds: Partial<Record<ActivityKind, Category>> = {
  approvalRequested: "decisions",

  sessionWaiting: "questions",
  succeeded: "completed",
  rejected: "failures",
  failed: "failures",
  stepFailed: "failures",
  branchFailed: "failures",

  deploymentFailed: "deployments",
  deploymentUnknown: "deployments",
  deploymentVerified: "deployments",

  stalled: "stalls",
  thresholdExceeded: "thresholds",
};
export function categoryOf(e: Activity): Category | undefined {
  if (e.recovery?.category === "rateLimit") return "rates";
  if (e.recovery?.category === "authentication") return "auth";
  if (
    e.kind === "githubFinished" &&
    e.github &&
    typeof e.github === "object" &&
    "environment" in e.github
  )
    return "deployments";
  if (e.timedOut) return "failures";
  if (e.outcome === "pause") return "decisions";
  if (e.milestone === "deploymentVerified") return "deployments";
  return Object.hasOwn(kinds, e.kind) ? kinds[e.kind] : undefined;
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
