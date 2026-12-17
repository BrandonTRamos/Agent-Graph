import { useState } from "react";
import type { Definition, Trigger } from "./definition";

const kinds = {
  schedule: "Schedule",
  github: "GitHub poll",
  webhook: "Webhook",
  workflow: "Workflow event",
  manual: "Manual",
  agent: "Agent",
};

function JsonField({
  label,
  value,
  change,
}: {
  label: string;
  value: unknown;
  change: (value: unknown) => void;
}) {
  const [text, set] = useState(() =>
    typeof value === "string" ? value : JSON.stringify(value ?? {}, null, 2),
  );
  return (
    <label>
      {label}
      <textarea
        rows={3}
        spellCheck={false}
        value={text}
        onChange={(e) => {
          const raw = e.target.value;
          set(raw);
          try {
            change(JSON.parse(raw));
          } catch {
            change(raw);
          }
        }}
      />
      {(typeof value !== "object" ||
        Array.isArray(value) ||
        value === null) && <small role="alert">Expected a JSON object</small>}
    </label>
  );
}

export function Triggers({
  draft,
  edit,
}: {
  draft: Definition;
  edit: (next: Definition) => void;
}) {
  const rules = draft.triggers ?? [];
  const overlap = draft.overlap ?? { policy: "parallel" };
  const update = (index: number, rule: Trigger) =>
    edit({ ...draft, triggers: rules.map((r, i) => (i === index ? rule : r)) });
  return (
    <>
      <b>Triggers</b>
      <label>
        Overlap policy
        <select
          name="overlapPolicy"
          value={overlap.policy}
          onChange={(e) =>
            edit({ ...draft, overlap: { ...overlap, policy: e.target.value } })
          }
        >
          <option value="parallel">Parallel</option>
          <option value="queue">Queue</option>
          <option value="skip">Skip</option>
          <option value="replace">Replace after cancellation</option>
        </select>
      </label>
      <small>
        Group by matching inputs. Leave empty to group the whole Workflow.
      </small>
      {Array.from(
        new Set([
          ...Object.keys(draft.inputs.properties),
          ...(overlap.groupBy ?? []),
        ]),
      ).map((name) => (
        <label className="ed-check" key={name}>
          <input
            type="checkbox"
            checked={overlap.groupBy?.includes(name) ?? false}
            onChange={(e) => {
              const groupBy = new Set(overlap.groupBy);
              if (e.target.checked) groupBy.add(name);
              else groupBy.delete(name);
              edit({
                ...draft,
                overlap: { ...overlap, groupBy: [...groupBy] },
              });
            }}
          />
          {name}
        </label>
      ))}
      {rules.map((r, i) => (
        <div key={i} className="ed-field">
          <label>
            Trigger ID
            <input
              value={r.id}
              onChange={(e) => update(i, { ...r, id: e.target.value })}
            />
          </label>
          <label>
            Source
            <select
              value={r.kind}
              onChange={(e) => {
                const kind = e.target.value as Trigger["kind"];
                update(i, {
                  kind,
                  id: r.id,
                  filter: r.filter,
                  inputs: r.inputs,
                  ...(kind === "schedule"
                    ? { everySeconds: 3600 }
                    : kind === "github"
                      ? { repository: "" }
                      : kind === "workflow"
                        ? { file: "" }
                        : {}),
                });
              }}
            >
              {Object.entries(kinds).map(([k, name]) => (
                <option key={k} value={k}>
                  {name}
                </option>
              ))}
            </select>
          </label>
          {r.kind === "schedule" && (
            <label>
              Interval in seconds
              <input
                type="number"
                min={1}
                value={r.everySeconds ?? ""}
                onChange={(e) =>
                  update(i, { ...r, everySeconds: Number(e.target.value) })
                }
              />
            </label>
          )}
          {r.kind === "github" && (
            <label>
              Repository
              <input
                placeholder="owner/repository"
                value={r.repository}
                onChange={(e) =>
                  update(i, { ...r, repository: e.target.value })
                }
              />
            </label>
          )}
          {r.kind === "workflow" && (
            <label>
              Workflow in this scope
              <input
                placeholder="review.workflow.json"
                value={r.file}
                onChange={(e) => update(i, { ...r, file: e.target.value })}
              />
            </label>
          )}
          {r.kind === "webhook" && (
            <small>Requires a private Host route in webhooks.json.</small>
          )}
          <JsonField
            label="Exact filters · JSON"
            value={r.filter ?? {}}
            change={(filter) => update(i, { ...r, filter })}
          />
          <small>
            Use dotted fields such as payload.action. All filters must match.
          </small>
          <JsonField
            label="Workflow inputs · JSON"
            value={r.inputs}
            change={(inputs) => update(i, { ...r, inputs })}
          />
          <small>
            {'Map values with "{{event.issue}}" or supply literals.'}
          </small>
          <button
            onClick={() =>
              edit({
                ...draft,
                triggers: rules.filter((_, index) => i !== index),
              })
            }
          >
            Remove Trigger
          </button>
        </div>
      ))}
      <button
        onClick={() => {
          let n = 1;
          while (rules.some((r) => r.id === "trigger" + n)) n++;
          edit({
            ...draft,
            triggers: [
              ...rules,
              {
                id: "trigger" + n,
                kind: "schedule",
                everySeconds: 3600,
                inputs: {},
              },
            ],
          });
        }}
      >
        Add Trigger
      </button>
      <p>
        <small>
          After saving, enable automatic Triggers under Trust and grants.
        </small>
      </p>
    </>
  );
}
