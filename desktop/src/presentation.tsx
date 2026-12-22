import { redact, restricted } from "./evidence";
import { ago } from "./words";
import { marks, StatusMark } from "./canvas/icons";
import type { Run, Attempt } from "./service";
export const capitalize = (value: string) =>
  value[0].toUpperCase() + value.slice(1);
const date = new Intl.DateTimeFormat(undefined, {
  month: "short",
  day: "numeric",
  hour: "numeric",
  minute: "2-digit",
  second: "2-digit",
});

// Given the time now, a recent time reads relative to it.
export function Time({ at, now }: { at: number; now?: number }) {
  const exact = date.format(at);
  return (
    <time
      dateTime={new Date(at).toISOString()}
      title={now === undefined ? new Date(at).toISOString() : exact}
    >
      {(now !== undefined && ago(at, now)) || exact}
    </time>
  );
}
export function Recovery({ value }: { value?: Attempt["recovery"] }) {
  if (!value || restricted(value)) return null;
  return (
    <p>
      {redact(value.category)} · {redact(value.nextAction)}
      {value.retryAt == null && value.resetAt != null && (
        <>
          {" "}
          · Reset <Time at={value.resetAt} />
        </>
      )}
      {value.retryAt != null && (
        <>
          {" "}
          · Retry scheduled for <Time at={value.retryAt} />
        </>
      )}
    </p>
  );
}

export function Status({ value }: { value: string }) {
  return (
    <span className={"status " + value}>
      {value in marks ? <StatusMark mark={value} /> : <i />}
      {capitalize(value)}
    </span>
  );
}

export const projectOf = (run: Run) =>
  run.project ??
  run.workspace?.source ??
  run.snapshot?.source?.project ??
  "Local";
export const workflowOf = (run: Run) =>
  run.workflow ??
  run.snapshot?.definition.name ??
  (run.seconds ? "Wait" : "Workflow");
export const title = (run: Run) =>
  run.title ?? (run.seconds ? `Wait · ${run.seconds} s` : workflowOf(run));
export function reason(attempt?: Attempt) {
  const text = attempt?.reason ?? attempt?.error;
  return text && redact(text);
}
