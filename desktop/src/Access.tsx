import type { Workflow } from "./editor/definition";
import { useState } from "react";
import { invokeOperation as invoke } from "./service";
import { ShieldCheck } from "lucide-react";
import { trustNames } from "./Approval";

type Trust = keyof typeof trustNames;
const levels = {
  none: "None",
  observe: "Observe",
  operate: "Operate",
  override: "Override",
};
interface Access {
  automation?: string;
  trust: Trust;
  token?: string;
  grants: { label: string; author: boolean; level: keyof typeof levels }[];
}

export function WorkflowAccess({
  source,
  workflow,
  disabled,
}: {
  source: { file: string; project?: string };
  workflow?: Workflow;
  disabled: boolean;
}) {
  const [access, setAccess] = useState<Access>();
  const [trust, choose] = useState<Trust>("onChange");
  const [open, toggle] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [confirm, setConfirm] = useState(false);
  async function action(
    op: import("./service").AccessOp,
    fields: Record<string, unknown> = {},
  ) {
    setBusy(true);
    setError("");
    setConfirm(false);
    try {
      const reply = await invoke<Access>("act", {
        operation: { op, source, ...fields },
      });
      if (op === "setTriggers") {
        setAccess(
          (previous) =>
            previous && {
              ...previous,
              automation: fields.label as string | undefined,
            },
        );
        return;
      }
      setAccess(reply);
      choose(reply.trust);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <div className="workflow-access">
      <button
        type="button"
        className="btn"
        aria-expanded={open}
        disabled={busy || disabled}
        onClick={() => {
          setAccess(undefined);
          toggle(!open);
          if (!open) void action("access");
        }}
      >
        <ShieldCheck />
        Trust and grants
      </button>
      {open && (
        <>
          {error && <p role="alert">{error}</p>}
          {access && (
            <fieldset disabled={busy || disabled}>
              <h2>Current trust · {trustNames[access.trust]}</h2>
              <label>
                Desktop and automatic start approval
                <select
                  value={trust}
                  onChange={(e) => choose(e.target.value as Trust)}
                >
                  {Object.entries(trustNames).map(([value, name]) => (
                    <option key={value} value={value}>
                      {name}
                    </option>
                  ))}
                </select>
              </label>
              <p>
                {trust === "trusted"
                  ? "Future edits run without start review. Gates and Full access still require a person."
                  : trust === "everyRun"
                    ? "Review every new Run."
                    : "Review execution changes, including referenced files."}
              </p>
              <p>
                Local agents can start this Workflow without a grant or start
                review. Step approvals and Full access controls still apply.
              </p>
              <button
                className="btn"
                disabled={trust === access.trust}
                onClick={() => action("setTrust", { trust })}
              >
                Save trust
              </button>
              {workflow &&
                (access.automation ||
                  workflow.definition.triggers?.some(
                    (r) => r.kind !== "manual" && r.kind !== "agent",
                  )) && (
                  <>
                    <h2>Automatic Triggers</h2>
                    <p>
                      {access.automation
                        ? "Bound to " + access.automation
                        : "Disabled"}{" "}
                      · Review and enable again after rule changes. Enabling
                      resets timers and polling history.
                    </p>
                    <pre style={{ whiteSpace: "pre-wrap" }}>
                      {JSON.stringify(
                        {
                          triggers: workflow.definition.triggers,
                          overlap: workflow.definition.overlap,
                        },
                        null,
                        2,
                      )}
                    </pre>
                    <form
                      onSubmit={(e) => {
                        e.preventDefault();
                        void action("setTriggers", {
                          revision: workflow.revision,
                          label: new FormData(e.currentTarget).get("grant"),
                        });
                      }}
                    >
                      <label>
                        Operate grant
                        <select
                          name="grant"
                          required
                          defaultValue={access.automation ?? ""}
                        >
                          <option value="">Choose a grant</option>
                          {access.grants
                            .filter((g) =>
                              ["operate", "override"].includes(g.level),
                            )
                            .map((g) => (
                              <option key={g.label}>{g.label}</option>
                            ))}
                        </select>
                      </label>
                      <button className="btn">Enable Triggers</button>
                      {access.automation && (
                        <button
                          type="button"
                          className="btn"
                          onClick={() =>
                            action("setTriggers", {
                              revision: workflow.revision,
                            })
                          }
                        >
                          Disable Triggers
                        </button>
                      )}
                    </form>
                  </>
                )}
              <h2>Agent grants</h2>
              {!access.grants.length && <p>No agent grants</p>}
              {access.grants.map((g) => (
                <div key={g.label} className="row">
                  <span>
                    {g.label} · {levels[g.level]}
                    {g.author && " · Author"}
                  </span>
                  <button
                    className="btn cancel"
                    onClick={() => action("revoke", { label: g.label })}
                  >
                    Revoke
                  </button>
                </div>
              ))}
              {access.token && (
                <label>
                  Copy this credential now. Only its digest is saved.
                  <input
                    readOnly
                    autoComplete="off"
                    value={access.token}
                    onFocus={(e) => e.currentTarget.select()}
                  />
                  <button
                    className="btn"
                    onClick={() => setAccess({ ...access, token: undefined })}
                  >
                    Hide credential
                  </button>
                </label>
              )}
              <form
                onSubmit={(e) => {
                  e.preventDefault();
                  const data = new FormData(e.currentTarget);
                  void action("grant", {
                    label: data.get("agentLabel"),
                    author: data.has("author"),
                    level: data.get("level"),
                  });
                }}
              >
                <label>
                  Agent name
                  <input
                    required
                    name="agentLabel"
                    maxLength={64}
                    autoComplete="off"
                  />
                </label>
                <label>
                  Run access
                  <select name="level" defaultValue="observe">
                    {Object.entries(levels).map(([value, name]) => (
                      <option key={value} value={value}>
                        {name}
                      </option>
                    ))}
                  </select>
                </label>
                <label className="author">
                  <input type="checkbox" name="author" />
                  Allow Workflow authoring
                </label>
                <p>
                  Observe reads Run history. Operate adds Run controls. Override
                  also permits supported interventions. Reusing a name replaces
                  its credential.
                </p>
                <button className="btn">Grant access</button>
              </form>
              {confirm && (
                <p>
                  Reimport resets trust to Approve on change and clears all
                  grants and remembered approvals for this Workflow.
                </p>
              )}
              <button
                className="btn cancel"
                onClick={() =>
                  confirm ? action("reimport") : setConfirm(true)
                }
              >
                {confirm ? "Confirm reimport" : "Reimport Workflow"}
              </button>
            </fieldset>
          )}
        </>
      )}
    </div>
  );
}
