// Recorded Runs of the editor mockup's story (docs/design/
// workflow-editor.workflow.json), shaped like the service's Watch frames:
// the Run as it stands and the events that led there. The overlay tests
// and the preview page both draw them.
import type { Activity, Attempt, Run, Step } from "../src/service";

const START = 1797500520000;
const FILE = "workflow-editor.workflow.json";

type Where = (string | number)[];

// Builds a Run and its events together, so each event matches the state.
export class Recorder {
  run: Run;
  events: Activity[] = [];
  private clock = START;

  constructor(id: number, title: string, snapshot: Run["snapshot"]) {
    this.run = {
      id,
      title,
      project: "Relay",
      workflow: snapshot?.definition.name,
      coordinator: "linux-01",
      startedAt: START,
      finishedAt: null,
      remainingEffects: null,
      status: "running",
      snapshot,
      steps: (snapshot?.definition.steps ?? []).map((s) => ({
        id: s.id,
        host: "linux-01",
        attempts: [],
      })),
    };
  }

  wait(seconds: number) {
    this.clock += seconds * 1000;
    return this;
  }

  // A Step by its path: ["fix", 2, "tests"] is tests in pass 2 of fix.
  private find(where: Where) {
    let scope = this.run;
    const callPath: NonNullable<Activity["callPath"]> = [];
    let step!: Step;
    for (let i = 0; i < where.length; i += 2) {
      const id = where[i] as string;
      step = scope.steps.find((s) => s.id === id)!;
      if (!step) {
        step = { id, host: "linux-01", attempts: [] };
        scope.steps.push(step);
      }
      if (i) callPath[callPath.length - 1].stepId = id;
      const pass = where[i + 1] as number | undefined;
      if (pass === undefined) break;
      step.iterations ??= [];
      scope = step.iterations[pass - 1] ??= {
        id: this.run.id,
        coordinator: "linux-01",
        startedAt: this.clock,
        finishedAt: null,
        remainingEffects: null,
        status: "running",
        steps: [],
      };
      callPath.push({ file: FILE, stepId: "", iteration: pass, attempt: 1 });
    }
    return { step, scope, callPath };
  }

  private emit(where: Where, kind: string, fields: Partial<Activity> = {}) {
    const { step, callPath } = this.find(where);
    const top = this.run.steps.find((s) => s.id === where[0])!;
    const attempt = step.attempts.at(-1)?.number ?? 1;
    if (callPath.length) callPath[callPath.length - 1].attempt = attempt;
    const event = {
      seq: this.events.length + 1,
      at: this.clock,
      runId: this.run.id,
      stepId: top.id,
      attempt: top.attempts.at(-1)?.number ?? 1,
      kind,
      ...(callPath.length ? { callPath: structuredClone(callPath) } : {}),
      ...fields,
    } as Activity;
    this.events.push(event);
    return event;
  }

  start(...where: Where) {
    // Starting a body Step starts its Loop and pass.
    for (let i = 1; i <= where.length; i += 2) {
      const { step } = this.find(where.slice(0, i));
      if (step.attempts.at(-1)?.status !== "running")
        step.attempts.push(this.attempt(step));
    }
    this.emit(where, "stepStarted");
    return this;
  }

  private attempt(step: Step): Attempt {
    return {
      number: step.attempts.length + 1,
      status: "running",
      startedAt: this.clock,
      finishedAt: null,
      output: null,
    };
  }

  finish(where: Where, status: "succeeded" | "failed", outputs?: unknown) {
    const { step } = this.find(where);
    const a = step.attempts.at(-1)!;
    Object.assign(a, { status, finishedAt: this.clock, outputs });
    this.emit(where, status === "failed" ? "stepFailed" : "stepSucceeded");
    return this;
  }

  message(where: Where, text: string, fields: Partial<Activity> = {}) {
    this.emit(where, "agentMessage", {
      message: text,
      data: { text } as Activity["data"],
      ...fields,
    });
    return this;
  }

  // A Review Round: the assignment, then each reviewer's activity.
  review(where: Where, reviewers: Reviewer[]) {
    this.emit(where, "reviewStarted", {
      data: {
        repository: "relay/exports",
        strategy: "unanimous",
        base: "c4b2621" + "0".repeat(33),
        head: "e862f10" + "0".repeat(33),
        diff: "src/export.ts\n- return createJob(key);\n+ return jobs.insertOrGet({ key });",
        reviewers,
      },
    } as Partial<Activity>);
    return this;
  }

  reviewer(where: Where, index: number, kind: string, data: unknown) {
    this.emit(where, kind, { reviewerIndex: index, data } as Partial<Activity>);
    return this;
  }

  decide(
    where: Where,
    verdict: "approve" | "requestChanges",
    rationale: string,
  ) {
    this.emit(where, "reviewFinished", {
      result: { verdict, rationale },
    } as Partial<Activity>);
    return this;
  }

  // The service records each route a finished Step takes.
  route(where: Where, to: string, reason?: string) {
    const { step } = this.find(where);
    step.attempts.at(-1)!.routing = reason ?? "→ " + to;
    this.emit(where, "routed", { to, ...(reason && { reason }) });
    return this;
  }

  // A pass ends. Routing back asks the Loop for another.
  endPass(loop: string, pass: number, again: boolean) {
    const owner = this.run.steps.find((s) => s.id === loop)!;
    const child = owner.iterations![pass - 1];
    Object.assign(child, { status: "succeeded", finishedAt: this.clock });
    if (again) (child as Run & { repeat?: boolean }).repeat = true;
    this.events.push({
      seq: this.events.length + 1,
      at: this.clock,
      runId: this.run.id,
      stepId: loop,
      attempt: 1,
      kind: "loopEvaluated",
      iteration: pass,
      limit: 5,
      remaining: 5 - pass,
      outcome: again ? "repeat" : "exit",
      reason: again
        ? "Pass routed back for another"
        : "Pass ended without routing back",
    } as Activity);
    return this;
  }
}

export interface Reviewer {
  id: string;
  area: string;
  provider: string;
  model: string;
  effort: string;
}

export const reviewers: Reviewer[] = [
  {
    id: "codex",
    area: "Data isolation",
    provider: "codex",
    model: "gpt-5",
    effort: "high",
  },
  {
    id: "claude",
    area: "Concurrency",
    provider: "claude",
    model: "claude-sonnet-4-5",
    effort: "high",
  },
];

const pass = (n: number, id: string) => ["fix", n, id];

// Both reviewers at work on pass 1, as in step-inspector.png.
export function reviewRunning(snapshot: Run["snapshot"]) {
  const r = new Recorder(184, "Prevent duplicate exports", snapshot);
  r.start(...pass(1, "implement")).wait(56);
  r.finish(pass(1, "implement"), "succeeded", { head: "e862f10" });
  r.route(pass(1, "implement"), "tests");
  r.start(...pass(1, "tests")).wait(8);
  r.finish(pass(1, "tests"), "succeeded", { exitCode: 0, stdout: "12 passed" });
  r.route(pass(1, "tests"), "review");
  r.start(...pass(1, "review"))
    .review(pass(1, "review"), reviewers)
    .wait(1);
  r.reviewer(pass(1, "review"), 0, "reviewerStarted", {
    prompt: "Check that export jobs are isolated per user.",
  });
  r.reviewer(pass(1, "review"), 1, "reviewerStarted", {
    prompt: "Check for duplicate jobs under concurrent requests.",
  });
  r.wait(20);
  r.reviewer(pass(1, "review"), 1, "agentMessage", {
    text: "Verifying concurrent requests",
  });
  r.reviewer(pass(1, "review"), 0, "agentMessage", {
    text: "Tracing the export key",
  });
  return r;
}

// Codex requests changes and Claude approves: the pass routes back to Fix
// and pass 2 begins, as in verdict.png.
export function splitVerdict(snapshot: Run["snapshot"]) {
  const r = reviewRunning(snapshot);
  const at = pass(1, "review");
  r.wait(12);
  r.reviewer(at, 1, "reviewerFinished", {
    report: {
      verdict: "approve",
      rationale:
        "The unique constraint prevents a second insert. Both callers receive the same job.",
      findings: [],
    },
  });
  r.wait(11);
  r.reviewer(at, 0, "reviewerFinished", {
    report: {
      verdict: "requestChanges",
      rationale:
        "The key omits the user ID. Include it and add a two-user test.",
      findings: [],
    },
  });
  r.decide(
    at,
    "requestChanges",
    "Codex found a missing user ID. Return to Implement fix, rerun tests, and request both reviews again.",
  );
  r.finish(at, "succeeded", { approved: false });
  r.route(at, "fix", "Changes requested. Return to Implement fix for pass 2.");
  r.endPass("fix", 1, true);
  r.wait(2).start(...pass(2, "implement"));
  r.message(pass(2, "implement"), "Adding the user ID to the export key");
  return r;
}
