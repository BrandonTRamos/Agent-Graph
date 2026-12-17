import { useEffect, useState } from "react";
import { invoke, Channel } from "@tauri-apps/api/core";

type Status = "running" | "paused" | "succeeded" | "cancelled" | "failed";
interface Attempt {
  number: number;
  startedAt: number;
  dueAt: number;
  finishedAt: number | null;
  status: Status;
  output: string | null;
  outputs?: Record<string, unknown>;
  prompt?: string;
  error?: string;
}
export interface Run {
  workspace?: import("./Projects").Workspace;
  id: number;
  seconds: number;
  current?: number;
  snapshot?: { definition: { name: string } };
  status: Status;
  coordinator: string;
  remainingEffects: string[] | null;
  startedAt: number;
  finishedAt: number | null;
  steps: { id: string; host: string; attempts: Attempt[] }[];
}
export interface Activity {
  seq: number;
  at: number;
  runId: number;
  stepId: string;
  attempt: number;
  kind: string;
  conditions?: unknown[];
  to?: string;
  remainingEffects?: string[];
}
interface Snapshot {
  cursor: number;
  runs: Run[];
  events: Activity[];
}
export type Action = "pause" | "resume" | "cancel" | "retry";
type Operation = { op: "start"; seconds: number } | { op: Action; id: number };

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
        if (stopped || closed) return;
        after = snapshot.cursor;
        setState((previous) => ({
          ...snapshot,
          events: [...previous.events, ...snapshot.events],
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
      const { run } = await invoke<{ run: Run }>("act", { operation });
      return run.id;
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  return { ...state, connected, act, error, disabled: busy || !connected };
}
