import { useEffect, useState } from "react";
import { restricted, type Visibility } from "./evidence";
import { invoke, Channel } from "@tauri-apps/api/core";

type Status =
  | "running"
  | "paused"
  | "succeeded"
  | "cancelled"
  | "failed"
  | "waiting"
  | "skipped";
interface Recovery extends Visibility {
  category: string;
  nextAction: string;
  retryAt?: number;
  resetAt?: number;
  fallback?: string;
}
export interface Attempt extends Visibility {
  recovery?: Recovery;
  external?: { action: "execute" | "reattach" | "verify" };
  session?: import("./Session").Session;
  workspace?: string;
  profile?: import("./editor/Command").Profile;
  resources?: Record<string, unknown>;
  deployment?: {
    status: "pending" | "absent" | "unknown" | "succeeded" | "failed";
    operation: unknown;
  };
  branch?: string;
  model?: string;
  inputs?: unknown;
  outputs?: unknown;
  prompt?: string;
  error?: string;
  artifacts?: unknown;
  diff?: string;
  reason?: string;
  routing?: string;
  iteration?: number;
  number: number;
  startedAt: number;
  dueAt?: number;
  finishedAt: number | null;
  status: Status;
  output: string | null;
}
export interface DecisionAction {
  op: "decide";
  id: number;
  decision: string;
  approve: boolean;
  reason: string;
  remember: boolean;
}
export interface Extension {
  op: "extendLoop";
  id: number;
  decision: string;
  additional: number;
  reason: string;
}
export interface Run extends Visibility {
  loopPause?: { id: string; stepId: string; limit: number };
  inputs?: unknown;
  outputs?: unknown;
  authorization?: {
    revision: string;
    trust: "onChange" | "everyRun" | "trusted";
    pending?: Visibility & {
      source?: { project?: string; file: string };
      call?: {
        stepId: string;
        iteration: number;
        inputs: unknown;
        trust: "onChange" | "everyRun" | "trusted";
        revision: string;
      };
      stepId: string;
      id: string;
      kind: "start" | "gate" | "fullAccess";
      detail: string;
      changes: { path: string; before?: unknown; after?: unknown }[];
    };
  };
  id: number;
  current?: number;
  seconds?: number;
  title?: string;
  project?: string;
  workflow?: string;
  decisions?: (Visibility & { title: string; stepId: string })[];
  workspace?: import("./Projects").Workspace;
  snapshot?: {
    files?: Record<string, string>;
    source?: { project?: string; file?: string };
    inputs?: unknown;
    children?: Record<string, Run["snapshot"]>;
    definition: {
      name: string;
      description?: string;
      metadata?: Record<string, unknown>;
      steps?: Definition[];
    };
  };
  status: Status;
  coordinator: string;
  remainingEffects: string[] | null;
  startedAt: number;
  finishedAt: number | null;
  steps: Step[];
}
export interface Definition {
  recovery?: Record<string, { fallback?: string }>;
  script?: string;
  scriptFile?: string;
  typescript?: import("./editor/definition").Step["typescript"];
  loop?: import("./editor/definition").Step["loop"];
  command?: import("./editor/Command").Command;
  id: string;
  name?: string;
  description?: string;
  metadata?: Record<string, unknown>;
  agent?: { provider: string; model: string; effort: string };
  github?: { action: string; repository: string; [key: string]: unknown };
  review?: { repository: string; strategy: string; [key: string]: unknown };
  approval?: string;
  profile?: unknown;
  waitSeconds?: number;
  parallel?: unknown;
  result?: Record<string, unknown>;
  position?: { x?: number; y?: number; editorGroup?: string };
  next?: {
    to: string;
    when?: {
      ref: string;
      exists?: boolean;
      equals?: unknown;
      fallback?: unknown;
    };
    metadata?: Record<string, unknown>;
  }[];
}
export interface Step extends Visibility, Definition {
  iterations?: Run[];
  limit?: number;
  parallel?: import("./ParallelBranches").Batch;
  reason?: string;
  status?: Status;
  host: string;
  attempts: Attempt[];
}
export interface TriggerActivity {
  id?: number;
  trigger?: string;
  sourceKind: string;
  source: { file: string; project?: string };
  status:
    | "requested"
    | "queued"
    | "skipped"
    | "started"
    | "failed"
    | "listening"
    | "ignored";
  reason: string;
  runId?: number;
}

export interface Activity extends Visibility {
  diff?: string;
  artifacts?: string;
  recovery?: Recovery;
  reviewerIndex?: number;
  request?: TriggerActivity;
  workspace?: import("./ParallelBranches").BranchWorkspace;
  resolutionAttempt?: number;
  data?: Visibility & {
    request?: string;
    stdout?: string;
    stderr?: string;
    exitCode?: number;
    timedOut?: boolean;
  };
  head?: string;
  rule?: string;
  specialty?: string;
  verdict?: string;
  decision?: string;
  // The Loop a loopExtended event extends: its Step and former limit.
  loop?: { id: string; limit: number; stepId: string };
  timedOut?: boolean;
  outputs?: unknown;
  outcome?: string;
  remaining?: number;
  limit?: number;
  github?: unknown;
  callPath?: {
    file: string;
    stepId: string;
    iteration: number;
    attempt: number;
  }[];
  value?: unknown;
  actor?: string;
  reason?: string;
  scope?: string;
  remember?: boolean;
  branchId?: string;
  branchStepId?: string;
  branchAttempt?: number;
  milestone?: string;
  error?: string;
  operation?: unknown;
  tool?: string;
  arguments?: unknown;
  result?: unknown;
  conditions?: unknown[];
  to?: string | null;
  // Where the conditions led, when an Override chose another route.
  originalTo?: string | null;
  message?: string;
  exitCode?: number;
  stderr?: string;
  stdout?: string;
  iteration?: number;
  seq: number;
  at: number;
  runId: number;
  stepId: string;
  attempt: number;
  kind: import("./activity").ActivityKind;
  remainingEffects?: string[];
}
interface Snapshot {
  cursor: number;
  runs: Run[];
  events: Activity[];
}
export type Action = "pause" | "resume" | "cancel" | "retry";
export type ProjectOp =
  | "projects"
  | "registerProject"
  | "inspectWorkspace"
  | "recoverWorkspace"
  | "cleanWorkspace"
  | "startProject"
  | "githubReadiness"
  | "providers";
export type AccessOp =
  "access" | "setTriggers" | "setTrust" | "grant" | "revoke" | "reimport";
type Source = import("./editor/definition").Source;
type WorkflowScope = "global" | "project";

export interface WorkflowCatalogStep {
  id: string;
  name?: string;
  kind:
    | "agent"
    | "review"
    | "command"
    | "github"
    | "typescript"
    | "deployment"
    | "loop"
    | "parallel"
    | "wait"
    | "data";
  group?: string;
  internal: boolean;
  summary?: string;
  approval: boolean;
  loopMaxIterations?: number;
}

export interface WorkflowCatalogEntry {
  source: Source;
  scope: WorkflowScope;
  projectId?: number;
  projectName?: string;
  name: string;
  description?: string;
  steps: WorkflowCatalogStep[];
  stepCount: number;
  keyStepCount: number;
  inputCount: number;
  triggerCount: number;
  hasApprovals: boolean;
  error?: string;
}

export interface WorkflowCatalogResponse {
  workflows: WorkflowCatalogEntry[];
}

type Operation =
  | Extension
  | DecisionAction
  | { op: "start"; seconds: number }
  | { op: Action; id: number };

type DesktopOperation =
  | Operation
  | { op: ProjectOp; [field: string]: unknown }
  | { op: AccessOp; source: Source; [field: string]: unknown }
  | { op: "listWorkflows" }
  | { op: "loadWorkflow"; source: Source }
  | {
      op: "saveWorkflow" | "validateWorkflow";
      source: Source;
      definition: unknown;
      revision?: string;
    }
  | {
      op: "startWorkflow";
      source: Source;
      inputs: unknown;
      revision?: string;
      mode: string;
      retentionDays?: number;
      branch?: string;
      trigger?: string;
    }
  | {
      op: "prompt";
      source: Source;
      file: string;
      text?: string;
      revision?: string;
    }
  | {
      op: "sessionAction";
      id: number;
      turn: string;
      action: string;
      text?: string;
    }
  | {
      op: "setNotifications";
      id: number;
      native: boolean;
      group: boolean;
      muted: string[];
      from?: string;
      until?: string;
    };
export function invokeOperation<T>(operation: DesktopOperation) {
  return invoke<T>("act", { operation });
}

export function notify(run: number, category: string) {
  return invoke<boolean>("notify", { run, category });
}

export function openActionsRun(owner: string, repository: string, id: string) {
  return invoke<void>("open_actions_run", { owner, repository, id });
}

export function useService() {
  const [connected, setConnected] = useState(false);
  const [state, setState] = useState<Snapshot>({
    cursor: 0,
    runs: [],
    events: [],
  });
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let after = 0;
    let stopped = false;
    let retry: number;
    function subscribe() {
      const updates = new Channel<Snapshot>();
      let closed = false;
      updates.onmessage = (snapshot) => {
        if (stopped || closed || snapshot.cursor < after) return;
        // Watch IDs are ordered globally, including events for other Runs.
        const events = snapshot.events.filter((event) => event.seq > after);
        after = snapshot.cursor;
        setState((previous) => ({
          ...snapshot,
          runs: snapshot.runs
            .filter((run) => !restricted(run))
            .map((run) => ({
              ...run,
              authorization:
                run.authorization?.pending &&
                (restricted(run.authorization.pending) ||
                  !run.steps.some(
                    (step) =>
                      step.id === run.authorization?.pending?.stepId &&
                      !restricted(step),
                  ))
                  ? undefined
                  : run.authorization,
              steps: run.steps.filter((step) => !restricted(step)),
              decisions: run.decisions?.filter(
                (decision) =>
                  !restricted(decision) &&
                  run.steps.some(
                    (step) => step.id === decision.stepId && !restricted(step),
                  ),
              ),
            })),
          events: [...previous.events, ...events],
        }));
        setConnected(true);
      };
      invoke("watch", { after, updates }).catch(() => {
        closed = true;
        if (stopped) return;
        setConnected(false);
        retry = window.setTimeout(subscribe, 1000);
      });
    }
    subscribe();
    return () => {
      stopped = true;
      clearTimeout(retry);
    };
  }, []);
  async function act(operation: Operation) {
    setBusy(true);
    setError("");
    try {
      const { run } = await invokeOperation<{ run: Run }>(operation);
      return run.id;
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  return { ...state, connected, act, error, disabled: busy || !connected };
}
