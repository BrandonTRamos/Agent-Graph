// What a pending decision asks and what each choice does, in words. Pure, so
// the approval panel only lays the result out.
import { words as spoken } from "./canvas/presentation.ts";
import { allSteps, findStep, placeOf } from "./editor/definition.ts";
import type { Step } from "./editor/definition";
import { evidence, hidden, redact } from "./evidence.ts";
import type { Run } from "./service";

const FULL_ACCESS = "reach files and credentials outside Workflow controls.";

const stepsOf = (run: Run) =>
  hidden(run.snapshot)
    ? []
    : ((run.snapshot?.definition.steps ?? []) as unknown as Step[]);
// As the graph names its cards.
const nameOf = (step: Step | undefined, id: string) =>
  redact((!hidden(step) && step?.name) || spoken(id));

export function approvalWords(run: Run) {
  const auth = run.authorization;
  const pending = auth?.pending;
  if (!pending) return;
  const steps = stepsOf(run);
  const call = pending.call;
  const id = call?.stepId ?? pending.stepId;
  const step = findStep(steps, id);
  const words = {
    explanation: undefined as string | undefined,
    rejecting: "Stops the Run before the Step starts.",
    reject: "Reject and stop",
  };
  if (pending.kind === "fullAccess") {
    const loop = placeOf(steps, id)?.loops.at(-1);
    const looped = allSteps(steps).some((s) =>
      allSteps(s.loop?.steps ?? []).some((b) => b.profile === "fullAccess"),
    );
    return {
      ...words,
      question: `Allow Full access for ${nameOf(step, id)}?`,
      // The service gives each Loop pass its own Full access decision.
      approving: call
        ? `Lets Full access Steps in pass ${call.iteration} of ${nameOf(loop, pending.stepId)} ${FULL_ACCESS} Later passes ask again unless you remember this decision.`
        : `Lets all Full access Steps in this Run ${FULL_ACCESS}` +
          (looped
            ? " Steps inside a Loop ask on every pass unless you remember this decision."
            : ""),
      approve: "Allow Full access",
    };
  }
  if (pending.kind === "gate")
    return {
      ...words,
      question: `Let ${nameOf(step, id)} proceed?`,
      approving:
        "Lets this Attempt proceed with the requested action." +
        (step?.profile === "fullAccess"
          ? " Full access is a separate decision."
          : ""),
      approve: "Approve and continue",
    };
  const first = pending.changes[0]?.path === "";
  return {
    ...words,
    question: first
      ? "Approve this Workflow?"
      : pending.changes.length
        ? "Approve this change?"
        : "Start this Run?",
    explanation: first
      ? "This is the first revision to approve, so there is no earlier one to compare. Read it in full under Technical details."
      : pending.changes.length
        ? undefined
        : "Nothing has changed since the last approved revision.",
    approving:
      auth.trust === "everyRun"
        ? "Starts this Run only. The next Run will ask again."
        : "Starts the Run and lets this exact revision run again without asking to start.",
    approve: "Approve and start",
  };
}

// Settings with a plain name. Any other change shows its path.
const settings: Record<string, string> = {
  "agent/provider": "provider",
  "agent/model": "model",
  "agent/effort": "effort",
  prompt: "prompt",
  promptFile: "prompt file",
  profile: "Execution Profile",
  approval: "approval request",
  waitSeconds: "wait in seconds",
  script: "script",
  scriptFile: "script file",
  "command/cwd": "working directory",
  "command/timeoutSeconds": "time limit in seconds",
  "typescript/target": "deployment target",
  "typescript/timeoutSeconds": "time limit in seconds",
  "github/action": "GitHub action",
  "github/repository": "repository",
  "review/strategy": "decision rule",
  "loop/maxIterations": "pass limit",
  "loop/onLimit": "action at the pass limit",
};

export interface ChangeWords {
  path: string;
  subject?: string;
  before?: string;
  after?: string;
}

export function changeWords(run: Run): ChangeWords[] {
  const changes = run.authorization?.pending?.changes ?? [];
  // The service compares Steps by position. When one was inserted or removed,
  // a position holds another Step, so its changes have no single owner.
  const moved = changes.flatMap(({ path }) =>
    /\/steps\/\d+\/id$/.test(path) ? [path.slice(0, -"/id".length)] : [],
  );
  const listOf = (path: string) => path.replace(/\/\d+$/, "");

  // A Step the snapshot withholds is neither named nor compared.
  const withheld = "A restricted Step";

  function subject(change: (typeof changes)[number]) {
    const { path } = change;
    if (path.startsWith("/files/"))
      return redact(
        path
          .slice("/files/".length)
          .replaceAll("~1", "/")
          .replaceAll("~0", "~"),
      );
    const [, main, body, rest] =
      /^\/definition\/steps\/(\d+)((?:\/loop\/steps\/\d+)*)(?:\/(.+))?$/.exec(
        path,
      ) ?? [];
    if (!main) return;
    let list = stepsOf(run);
    let step: Step | undefined;
    for (const index of [main, ...(body.match(/\d+/g) ?? [])]) {
      step = list[+index];
      if (hidden(step)) return withheld;
      list = step?.loop?.steps ?? [];
    }
    if (moved.some((at) => path === at || path.startsWith(at + "/"))) return;
    if (rest) {
      const setting = Object.hasOwn(settings, rest) && settings[rest];
      return step && setting && `${nameOf(step, step.id)}, ${setting}`;
    }
    if (moved.some((at) => listOf(at) === listOf(path))) return;
    if ("before" in change === "after" in change) return;
    const { id } = (change.after ?? change.before) as Step;
    return "after" in change
      ? `${nameOf(step, id)}, Step added`
      : `${nameOf(undefined, id)}, Step removed`;
  }

  return changes.map((change) => {
    const about = subject(change) || undefined;
    const words = (value: unknown) =>
      about === withheld ? "Restricted" : evidence(value);
    return {
      path: change.path,
      subject: about,
      before: "before" in change ? words(change.before) : undefined,
      after: "after" in change ? words(change.after) : undefined,
    };
  });
}
