// The service must authorize and redact before sending. Also honor visibility
// markers on individual evidence values and mask common credential formats.
export interface Visibility {
  visibility?: "public" | "restricted";
  sensitive?: boolean;
}

export function restricted(value: Visibility) {
  return value.sensitive || value.visibility === "restricted";
}

// A value the service marked as restricted or sensitive.
export const hidden = (value: unknown) =>
  !!value && typeof value === "object" && !!restricted(value as Visibility);

export function redact(value: string) {
  return value
    .replace(
      /(?:gh[pousr]_|github_pat_|\bsk-|xox[baprs]-)[a-z0-9_-]{8,}|(?:AKIA|ASIA)[A-Z0-9]{16}/gi,
      "[Redacted]",
    )
    .replace(/\b(Bearer|Basic)\s+[^\s"',]+/gi, "$1 [Redacted]")
    .replace(
      /(?:\b|(?<=_))(token|password|secret|api[_-]?key|authorization|credential|private[_-]?key|access[_-]?key|cookie)(["']?\s*[:=]\s*["']?)[^\s"',]+/gi,
      "$1$2[Redacted]",
    );
}

export function evidence(data: unknown) {
  if (data === undefined) return "Unavailable";
  if (data === "") return "Empty string";
  if (typeof data === "string") return redact(data);
  if (data && typeof data === "object" && Object.keys(data).length === 0)
    return Array.isArray(data) ? "Empty list" : "Empty object";
  return JSON.stringify(
    data,
    (key, value) => {
      if (
        /password|secret|token|api[_-]?key|authorization|credential|private[_-]?key|access[_-]?key|cookie/i.test(
          key,
        )
      )
        return "[Redacted]";
      if (value && typeof value === "object" && restricted(value))
        return "[Redacted]";
      return typeof value === "string" ? redact(value) : value;
    },
    2,
  );
}

// A public event can reference a Step or Attempt whose visibility changed on
// reconnect. Apply the current authorization before building *any* client view.
export function visibleActivity(
  run: import("./service").Run,
  events: import("./service").Activity[],
) {
  const steps = new Map(run.steps.map((s) => [s.id, s]));
  return events.filter((e) => {
    if (e.runId !== run.id) return false;
    let step = steps.get(e.stepId);
    if (!step) return false;
    function hidden(s: typeof step, number: number, iteration = 1) {
      if (!s) return false;
      const a = s.attempts.find(
        (a) => a.number === number && (a.iteration ?? 1) === iteration,
      );
      return restricted(s) || (a && restricted(a));
    }
    if (hidden(step, e.attempt, e.callPath?.length ? 1 : e.iteration))
      return false;
    for (const call of e.callPath ?? []) {
      const child: import("./service").Run | undefined =
        step?.iterations?.[call.iteration - 1];
      if (child && restricted(child)) return false;
      step = child?.steps.find((s) => s.id === call.stepId);
      if (hidden(step, call.attempt)) return false;
    }
    if (e.branchId && step?.parallel) {
      const batch = step.parallel;
      if (restricted(batch)) return false;
      const branch = batch.branches.find((b) => b.id === e.branchId);
      if (
        branch &&
        (restricted(branch) ||
          hidden(
            branch.steps.find((s) => s.id === e.branchStepId),
            e.branchAttempt ?? 1,
          ))
      )
        return false;
    }
    return true;
  });
}
