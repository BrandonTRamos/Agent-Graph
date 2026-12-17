import { invokeOperation as invoke } from "./service";
import { useState } from "react";
import { redact } from "./evidence";

export interface Session {
  id: string;
  turn: string;
  provider: string;
  model: string;
  effort: string;
  actions: string[];
  request?: string;
}

export function SessionControls({
  session,
  id,
}: {
  session: Session;
  id: number;
}) {
  const [text, edit] = useState("");
  const [error, show] = useState("");
  const [busy, setBusy] = useState(false);
  async function send(action: string) {
    setBusy(true);
    show("");
    try {
      await invoke("act", {
        operation: {
          op: "sessionAction",
          id,
          turn: session.turn,
          action,
          ...(needsText(action) ? { text } : {}),
        },
      });
      edit("");
    } catch (e) {
      show(String(e));
    } finally {
      setBusy(false);
    }
  }
  function needsText(action: string) {
    return action === "reply" || action === "redirect";
  }
  return (
    <section aria-label="Agent Session">
      <strong>
        {redact(session.provider)} · {redact(session.model)} ·{" "}
        {redact(session.effort)}
      </strong>
      {session.request && <pre>{redact(session.request)}</pre>}
      {session.actions.some(needsText) && (
        <textarea
          aria-label="Session instructions"
          name="sessionText"
          placeholder="Instructions"
          value={text}
          onChange={(e) => edit(e.target.value)}
        />
      )}
      <div className="row">
        {session.actions.map((action) => (
          <button
            className="btn"
            key={action}
            disabled={busy || (needsText(action) && !text.trim())}
            onClick={() => send(action)}
          >
            {action[0].toUpperCase() + action.slice(1)}
          </button>
        ))}
      </div>
      {error && <p role="alert">{error}</p>}
    </section>
  );
}
