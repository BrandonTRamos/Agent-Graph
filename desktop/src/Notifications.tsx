import { invoke } from "@tauri-apps/api/core";
import { useEffectEvent, useEffect, useRef, useState, useMemo } from "react";
import { Bell, X } from "lucide-react";
import { redact, restricted, visibleActivity } from "./evidence";
import { projectOf, workflowOf, Time } from "./presentation";
import type { Run, Activity } from "./service";

const labels = {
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
type Category = keyof typeof labels;
const kinds: Record<string, Category> = {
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
interface Preferences {
  native?: boolean;
  group: boolean;
  from: string;
  until: string;
  quiet: boolean;
  muted: Category[];
}
const defaults: Preferences = {
  group: true,
  from: "22:00",
  until: "07:00",
  quiet: false,
  muted: [],
};
type Rules = Record<string, Preferences>;
const keyOf = (run: Run) =>
  JSON.stringify([
    run.snapshot?.source?.project ?? projectOf(run),
    run.snapshot?.source?.file ?? workflowOf(run),
  ]);
interface Alert {
  id: string;
  run: Run;
  category: Category;
  text: string;
  step: string;
  event?: Activity;
}
function categoryOf(e:Activity):Category|undefined {
  if(e.recovery?.category==="rateLimit")return "rates";
  if(e.recovery?.category==="authentication")return "auth";
  if(e.kind==="githubFinished" && e.github && typeof e.github==="object" && "environment" in e.github)return "deployments";
  if(e.timedOut)return "failures";
  if(e.outcome==="pause")return "decisions";
  if(e.milestone==="deploymentVerified")return "deployments";
  return Object.hasOwn(kinds,e.kind)?kinds[e.kind]:undefined;
}
function collect(runs: Run[], events: Activity[]) {
  const alerts: Alert[] = [];
  const byRun = new Map<number, Activity[]>();
  for (const e of events) {
    if (restricted(e)||!categoryOf(e))continue;
    const list = byRun.get(e.runId) ?? [];
    list.push(e);
    byRun.set(e.runId, list);
  }
  for (const run of runs) {
    const pending = run.authorization?.pending ?? run.loopPause;
    const list = visibleActivity(run, byRun.get(run.id) ?? []);
    for (const event of list) {
      const category=categoryOf(event)!;
      if (
        category === "decisions" &&
        (!pending || (event.decision && event.decision !== pending.id))
      )
        continue;
      const summary = event.timedOut
        ? "Command timed out"
        : event.kind.replace(/[A-Z]/g, (m) => " " + m.toLowerCase());
      const request =
        event.kind === "sessionWaiting" && event.data && !restricted(event.data)
          ? event.data.request
          : undefined;
      alerts.push({
        id: "e" + event.seq,
        run,
        category,
        event,
        step: event.stepId,
        text: redact(
          request ?? event.message ?? event.error ?? event.reason ?? summary,
        ),
      });
    }
    if (
      pending &&
      !list.some(
        (e) =>
          (e.kind === "approvalRequested" && e.decision === pending.id) ||
          (e.outcome === "pause" && e.stepId === pending.stepId),
      )
    )
      alerts.push({
        id: "d" + run.id + pending.id,
        run,
        category: "decisions",
        step: pending.stepId,
        text: run.loopPause ? "Loop limit reached" : "Review execution",
      });
    for (const decision of run.decisions ?? [])
      alerts.push({
        id: JSON.stringify([run.id, decision.stepId, decision.title]),
        run,
        category: "decisions",
        step: decision.stepId,
        text: redact(decision.title),
      });
  }
  return alerts.sort(
    (a, b) => (b.event?.seq ?? Infinity) - (a.event?.seq ?? Infinity),
  );
}

function quiet(p: Preferences) {
  if (!p.quiet) return false;
  const now = new Date().toTimeString().slice(0, 5);
  return p.from < p.until
    ? now >= p.from && now < p.until
    : now >= p.from || now < p.until;
}

export function Notifications({
  runs,
  events,
  active,
  replaying,
  open,
}: {
  runs: Run[];
  events: Activity[];
  active?: Run;
  replaying: boolean;
  open: (id: number, step: string, event?: Activity) => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [rules, set] = useState<Rules>(() => {
    try {
      return JSON.parse(localStorage.getItem("notifications") ?? "{}") ?? {};
    } catch {
      return {};
    }
  });
  const [workflow, select] = useState("");
  const [expanded, expand] = useState(false);
  const [preferences, toggle] = useState(false);
  const [banner, show] = useState<string>();
  const [nativeError, failed] = useState(false);
  const previous = useRef<Set<string>>(undefined);
  const alerts = useMemo(() => collect(runs, events), [runs, events]);
  const visible = alerts.filter(
    (a) => !(rules[keyOf(a.run)] ?? defaults).muted.includes(a.category),
  );
  const activated = useEffectEvent((id: string) => {
    const destination = visible.find((a) => a.id === id);
    if (destination && !replaying && !document.querySelector("dialog[open]"))
      visit(destination);
  });
  useEffect(() => {
    if (!runs.length) return;
    const seen = previous.current;
    previous.current = new Set(alerts.map((a) => a.id));
    if (!seen || replaying) return;
    const incoming = visible.filter(
      (a) => !seen.has(a.id) && !quiet(rules[keyOf(a.run)] ?? defaults),
    );
    if (incoming.length) show(incoming[0].id);
    const sent = new Set<string>();
    for (const a of incoming) {
      const p = rules[keyOf(a.run)];
      const group = a.run.id + "-" + a.category;
      if (!p?.native || (p.group && sent.has(group))) continue;
      sent.add(group);
      void invoke<boolean>("notify", {
        run: a.run.id,
        category: labels[a.category],
      })
        .then((open) => {
          if (open) activated(a.id);
        })
        .catch(() => failed(true));
    }
  }, [alerts, replaying]);
  useEffect(() => {
    if (!banner) return;
    const timer = window.setTimeout(() => show(undefined), 7000);
    return () => clearTimeout(timer);
  }, [banner]);
  const latest = visible.find((a) => a.id === banner);
  const workflows = new Map(runs.map((r) => [keyOf(r), r]));
  const groups = new Map<string, Alert[]>();
  if (expanded)
    for (const a of visible) {
      const key = (rules[keyOf(a.run)] ?? defaults).group
        ? a.run.id + "-" + a.category
        : a.id;
      const group = groups.get(key) ?? [];
      group.push(a);
      groups.set(key, group);
    }
  function visit(a: Alert) {
    dialog.current?.close();
    show(undefined);
    open(a.run.id, a.step, a.category === "decisions" ? undefined : a.event);
  }
  const prefs = rules[workflow] ?? defaults;
  function change(patch: Partial<Preferences>) {
    const next = { ...rules, [workflow]: { ...prefs, ...patch } };
    localStorage.setItem("notifications", JSON.stringify(next));
    set(next);
    const selected=workflows.get(workflow);
    const p=next[workflow];
    if(selected?.snapshot?.source?.file) void invoke("act",{operation:{op:"setNotifications",id:selected.id,native:!!p.native,group:p.group,muted:p.muted,from:p.quiet?p.from:undefined,until:p.quiet?p.until:undefined}}).catch(()=>failed(true));
  }
  if (replaying) return null;
  return (
    <>
      <button
        aria-label="Notifications"
        title="Notifications"
        onClick={() => {
          select(
            active ? keyOf(active) : (workflows.keys().next().value ?? ""),
          );
          expand(true);
          toggle(false);
          show(undefined);
          dialog.current?.showModal();
        }}
      >
        <Bell />
        {visible.length || ""}
      </button>
      {latest && (
        <div className="toast" role="status">
          <button onClick={() => visit(latest)}>
            #{latest.run.id} · {latest.text}
          </button>
          <button aria-label="Dismiss alert" onClick={() => show(undefined)}>
            <X />
          </button>
        </div>
      )}
      <dialog
        onClose={() => expand(false)}
        ref={dialog}
        className="alerts"
        aria-label="Notifications"
      >
        <div className="row">
          <h2 className="copy">Notifications</h2>
          <button className="btn" onClick={() => toggle(!preferences)}>
            {preferences ? "Alerts" : "Preferences"}
          </button>
          <button
            aria-label="Close notifications"
            onClick={() => dialog.current?.close()}
          >
            <X />
          </button>
        </div>
        {expanded &&
          (preferences ? (
            workflows.size ? (
              <div className="preferences">
                <select
                  aria-label="Workflow"
                  value={workflow}
                  onChange={(e) => select(e.target.value)}
                >
                  {[...workflows].map(([key, r]) => (
                    <option key={key} value={key}>
                      {projectOf(r)} · {workflowOf(r)} ·{" "}
                      {r.snapshot?.source?.file}
                    </option>
                  ))}
                </select>
                <b>{workflowOf(workflows.get(workflow) ?? runs[0])}</b>
                <label>
                  <input
                    type="checkbox"
                    checked={prefs.group}
                    onChange={(e) => change({ group: e.target.checked })}
                  />{" "}
                  Group related alerts
                </label>
                <label>
                  <input
                    type="checkbox"
                    aria-label="Linux notifications"
                    checked={!!prefs.native}
                    onChange={(e) => change({ native: e.target.checked })}
                  />{" "}
                  Linux notifications
                </label>
                {nativeError && (
                  <p role="alert">
                    Linux notifications unavailable. Check notify-send and the
                    desktop notification service.
                  </p>
                )}
                <label>
                  <input
                    type="checkbox"
                    aria-label="Quiet hours"
                    checked={prefs.quiet}
                    onChange={(e) => change({ quiet: e.target.checked })}
                  />{" "}
                  Quiet hours
                </label>
                {prefs.quiet && (
                  <div className="row">
                    <input
                      type="time"
                      aria-label="From"
                      value={prefs.from}
                      onChange={(e) => change({ from: e.target.value })}
                    />{" "}
                    to
                    <input
                      type="time"
                      aria-label="Until"
                      value={prefs.until}
                      onChange={(e) => change({ until: e.target.value })}
                    />{" "}
                    local time
                  </div>
                )}
                <p>Quiet hours silence banners. Alerts stay here.</p>
                {(Object.keys(labels) as Category[]).map((c) => {
                  const muted = prefs.muted.includes(c);
                  return (
                    <button
                      key={c}
                      aria-label={
                        (muted ? "Enable " : "Mute ") + labels[c].toLowerCase()
                      }
                      aria-pressed={!muted}
                      onClick={() =>
                        change({
                          muted: muted
                            ? prefs.muted.filter((k) => k !== c)
                            : [...prefs.muted, c],
                        })
                      }
                    >
                      {labels[c]} <span>{muted ? "Off" : "On"}</span>
                    </button>
                  );
                })}
              </div>
            ) : (
              <p>No Workflows yet</p>
            )
          ) : (
            <>
              {!visible.length && <p className="empty">No notifications</p>}
              {[...groups].map(([key, group]) => (
                <details key={key} open>
                  <summary>
                    {labels[group[0].category]} · {group.length} ·{" "}
                    {workflowOf(group[0].run)} #{group[0].run.id}
                  </summary>
                  {group.map((a) => (
                    <button
                      key={a.id}
                      aria-label={a.text}
                      onClick={() => visit(a)}
                    >
                      <span className="copy">
                        {a.step} · {a.text}
                      </span>
                      {a.event && <Time at={a.event.at} />}
                    </button>
                  ))}
                </details>
              ))}
            </>
          ))}
      </dialog>
    </>
  );
}
