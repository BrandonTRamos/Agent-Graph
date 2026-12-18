import { invokeOperation as invoke } from "../service";
import { useEffect, useState } from "react";
import type { Definition, Source, Step } from "./definition";

const providerNames: Record<string, string> = {
  codex: "Codex",
  claude: "Claude Code",
  agy: "Google Antigravity CLI",
};

interface Provider {
  installed: boolean;
  signedIn: boolean | null;
  reason?: string;
  limitations?: string;
  version?: string;
  actions: string[];
  models: { id: string; efforts: string[] }[];
}

export function agentStep(): Partial<Step> & Pick<Step, "outputs"> {
  return {
    agent: { provider: "codex", model: "", effort: "" },
    prompt: "",
    profile: "readOnly",
    outputs: {
      type: "object",
      properties: { answer: { type: "string" } },
      required: ["answer"],
    },
  };
}
export function AgentFields({
  draft,
  step,
  update,
  inPath = false,
}: {
  draft: Definition;
  step: Step;
  update: (patch: Partial<Step>) => void;
  // An Agent in a Parallel path always starts fresh and never confirms.
  inPath?: boolean;
}) {
  const agent = step.agent!;
  const [catalog, setCatalog] = useState<Record<string, Provider>>({});
  const [error, setError] = useState("");
  const [refresh, reload] = useState(0);
  useEffect(() => {
    let active = true;
    setError("");
    invoke<Record<string, Provider>>("act", { operation: { op: "providers" } })
      .then((data) => {
        if (active) setCatalog(data);
      })
      .catch((e) => {
        if (active) setError(String(e));
      });
    return () => {
      active = false;
    };
  }, [refresh]);
  const current = catalog[agent.provider];
  const model = current?.models.find((m) => m.id === agent.model);
  const change = (patch: Partial<typeof agent>) =>
    update({ agent: { ...agent, ...patch } });
  const choices = draft.steps.filter(
    (s) =>
      s !== step &&
      s.agent?.provider === agent.provider &&
      s.profile === step.profile,
  );
  return (
    <>
      <label>
        Provider
        <select
          value={agent.provider}
          onChange={(e) =>
            change({
              provider: e.target.value,
              model: "",
              effort: "",
              resume: undefined,
            })
          }
        >
          {[...new Set([agent.provider, ...Object.keys(catalog)])].map((id) => (
            <option key={id} value={id}>
              {providerNames[id] ?? id}
            </option>
          ))}
        </select>
      </label>
      <small role="status">
        {error ||
          (current
            ? [
                current.installed
                  ? "Installed " + (current.version ?? "")
                  : "Missing",
                current.signedIn === null
                  ? "Sign-in unknown"
                  : current.signedIn
                    ? "Signed in"
                    : "Signed out",
                current.reason || current.actions.join(", "),
                current.limitations,
              ]
                .filter(Boolean)
                .join(" · ")
            : "Checking provider…")}
      </small>
      <button onClick={() => reload(refresh + 1)}>Refresh providers</button>
      <label>
        Model
        <select
          value={agent.model}
          onChange={(e) => change({ model: e.target.value, effort: "" })}
        >
          <option value="">Choose model</option>
          {agent.model && !model && <option disabled>{agent.model}</option>}
          {current?.models.map((m) => (
            <option key={m.id}>{m.id}</option>
          ))}
        </select>
      </label>
      <label>
        Reasoning effort
        <select
          value={agent.effort}
          onChange={(e) => change({ effort: e.target.value })}
        >
          <option value="">Choose effort</option>
          {agent.effort && !model?.efforts.includes(agent.effort) && (
            <option disabled>{agent.effort}</option>
          )}
          {model?.efforts.map((e) => (
            <option key={e}>{e}</option>
          ))}
        </select>
      </label>
      {current && agent.effort && !model?.efforts.includes(agent.effort) && (
        <p role="alert">Selected model or effort unavailable.</p>
      )}
      <label>
        Execution Profile
        <select
          value={String(step.profile)}
          onChange={(e) =>
            update({
              profile: e.target.value,
              agent: { ...agent, resume: undefined },
            })
          }
        >
          <option value="readOnly">Read-only</option>
          <option value="developer">Developer</option>
        </select>
      </label>
      {!inPath && (
        <>
          <label>
            Agent Session
            <select
              value={agent.resume ?? ""}
              onChange={(e) => change({ resume: e.target.value || undefined })}
            >
              <option value="">Start fresh</option>
              <option value="loop.previous">
                Resume this Step from the previous Iteration
              </option>
              {agent.resume &&
                agent.resume !== "loop.previous" &&
                !choices.some((s) => s.id === agent.resume) && (
                  <option disabled value={agent.resume}>
                    Unavailable · {agent.resume}
                  </option>
                )}
              {choices.map((s) => (
                <option key={s.id} value={s.id}>
                  Resume · {s.name || s.id} ({s.id})
                </option>
              ))}
            </select>
          </label>
          <label>
            <input
              type="checkbox"
              checked={!!agent.confirmTools}
              onChange={(e) => change({ confirmTools: e.target.checked })}
            />{" "}
            Confirm each command within profile
          </label>
        </>
      )}
    </>
  );
}

interface Prompt {
  text: string;
  workflows: string[];
  revision: string;
}
export function SharedPrompt({
  source,
  file,
  saved,
}: {
  source: Source;
  file: string;
  saved: (text: string) => void;
}) {
  const [loaded, setLoaded] = useState<Prompt>();
  const [text, edit] = useState("");
  const [notice, show] = useState("");
  const [busy, setBusy] = useState(false);
  async function submit(write: boolean) {
    setBusy(true);
    try {
      const next = await invoke<Prompt>("act", {
        operation: {
          op: "prompt",
          source,
          file,
          ...(write ? { revision: loaded?.revision, text } : {}),
        },
      });
      setLoaded(next);
      edit(next.text);
      if (write) saved(next.text);
      show(write ? "Prompt saved" : "");
    } catch (e) {
      show(String(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <>
      <button disabled={busy} onClick={() => submit(false)}>
        Load Prompt and check impact
      </button>
      {loaded && (
        <small>
          Affected Workflows · {loaded.workflows.join(", ") || "None saved yet"}
        </small>
      )}
      <label>
        Shared Markdown
        <textarea
          value={text}
          rows={5}
          onChange={(e) => edit(e.target.value)}
        />
      </label>
      <button
        disabled={busy || !text.trim() || text === loaded?.text}
        onClick={() => submit(true)}
      >
        {loaded ? "Save shared Prompt" : "Create Prompt"}
      </button>
      {notice && <small role="status">{notice}</small>}
    </>
  );
}
