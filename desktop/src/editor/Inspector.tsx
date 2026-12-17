import { AgentFields, SharedPrompt } from "./Agent";
import { GitHubFields } from "./GitHub";
import { ScriptInputs, ScriptSetup } from "./TypeScript";
import { CallSetup } from "./Composition";
import { CommandFields } from "./Command";
import { Routes } from "./Routes";
import { useState } from "react";
import { Trash2 } from "lucide-react";
import { StepSymbol } from "./Graph";
import { editMetadata, isInternalStep, stepKindLabel } from "./definition";
import reviewContract from "../../../service/src/run/review.contract.json";
import type { Definition, Step } from "./definition";
import { Expression, Fields, Mapping, variables } from "./Fields";

export function Inspector({
  source,
  onOpenSubworkflow,
  promptSaved,
  draft,
  step,
  update,
  files,
  error,
  remove,
  routing,
}: {
  onOpenSubworkflow: (step: Step) => void;
  source: import("./definition").Source;
  promptSaved: (text: string) => void;
  draft: Definition;
  step: Step;
  update: (patch: Partial<Step>) => void;
  files: Record<string, string>;
  error: string;
  remove: () => void;
  routing: boolean;
}) {
  const [tab, setTab] = useState(routing ? "Routes" : "Setup");
  const options = variables(draft, step);
  const outputs = step.outputs ?? { type: "object", properties: {} };
  const promptError = error.includes(step.id + ".prompt") ? error : "";
  return (
    <>
      <div className="ed-row">
        <StepSymbol step={step} />
        <div>
          <b>{stepKindLabel(step)} Step</b>
          <small>{step.id}</small>
        </div>
        <button aria-label="Remove Step" onClick={remove}>
          <Trash2 />
        </button>
      </div>
      <div className="ed-tabs">
        {(step.result || step.typescript
          ? ["Setup", "Inputs", "Outputs", "Routes"]
          : step.agent
            ? ["Setup", "Outputs", "Routes"]
            : ["Setup", "Routes"]
        ).map((t) => (
          <button key={t} aria-pressed={tab === t} onClick={() => setTab(t)}>
            {t}
          </button>
        ))}
      </div>
      {tab === "Routes" && <Routes {...{ draft, step, update, error }} />}
      {tab === "Setup" && (
        <>
          <label>
            Step name
            <input
              name="stepName"
              value={step.name ?? ""}
              onChange={(e) => update({ name: e.target.value })}
            />
          </label>
          <label>
            Summary
            <input
              name="stepSummary"
              placeholder="What does this step do?"
              value={
                typeof step.metadata?.summary === "string"
                  ? step.metadata.summary
                  : ""
              }
              onChange={(e) =>
                update({
                  metadata: editMetadata(
                    step.metadata,
                    "summary",
                    e.target.value,
                  ),
                })
              }
            />
          </label>
          <label className="ed-check">
            <input
              type="checkbox"
              name="internal"
              checked={isInternalStep(step)}
              onChange={(e) => {
                const value = e.target.checked;
                const byDefault = stepKindLabel(step) === "Data";
                update({
                  metadata: editMetadata(
                    step.metadata,
                    "internal",
                    value === byDefault ? undefined : value,
                  ),
                });
              }}
            />
            Internal / plumbing step
          </label>
          <label>
            Group
            <input
              name="group"
              placeholder="No group"
              list="editor-groups"
              value={step.position?.editorGroup ?? ""}
              onChange={(e) =>
                update({
                  position: {
                    ...step.position,
                    editorGroup: e.target.value || undefined,
                  },
                })
              }
            />
          </label>
          <datalist id="editor-groups">
            {Array.from(
              new Set(draft.steps.map((s) => s.position?.editorGroup)),
            )
              .filter(Boolean)
              .map((name) => (
                <option key={name} value={name} />
              ))}
          </datalist>
          {step.subworkflow ? (
            <CallSetup
              {...{
                draft,
                step,
                update,
                project: source.project,
                onOpenSubworkflow,
              }}
            />
          ) : step.review ? (
            <ReviewSetup
              review={step.review}
              update={update}
              error={error.includes(step.id + ".review") ? error : ""}
            />
          ) : step.github ? (
            <GitHubFields step={step} update={update} />
          ) : step.typescript ? (
            <ScriptSetup {...{ step, update, files }} />
          ) : step.command ? (
            <CommandFields step={step} update={update} />
          ) : !step.result && !step.agent ? (
            <pre>{JSON.stringify(step.parallel ?? step.loop, null, 2)}</pre>
          ) : (
            <>
              {step.agent ? (
                <AgentFields {...{ draft, step, update }} />
              ) : (
                <label>
                  Wait (seconds)
                  <input
                    type="number"
                    min={1}
                    max={86400}
                    placeholder="No delay"
                    value={step.waitSeconds ?? ""}
                    onChange={(e) =>
                      update({
                        waitSeconds: e.target.value
                          ? Number(e.target.value)
                          : undefined,
                      })
                    }
                  />
                </label>
              )}
              <label>
                Prompt
                <select
                  value={step.promptFile !== undefined ? "file" : "inline"}
                  onChange={(e) =>
                    update(
                      e.target.value === "file"
                        ? { promptFile: "", prompt: undefined }
                        : {
                            promptFile: undefined,
                            prompt: files[step.promptFile!] ?? "",
                          },
                    )
                  }
                >
                  <option value="inline">Inline Markdown</option>
                  <option value="file">Markdown file</option>
                </select>
              </label>
              {step.promptFile !== undefined ? (
                <>
                  <label>
                    Markdown path
                    <input
                      name="promptFile"
                      placeholder="prompts/review.md"
                      value={step.promptFile}
                      aria-invalid={!!promptError}
                      onChange={(e) => update({ promptFile: e.target.value })}
                    />
                    {promptError && <span role="alert">{promptError}</span>}
                  </label>
                  {step.promptFile && (
                    <SharedPrompt
                      key={step.promptFile}
                      file={step.promptFile}
                      source={source}
                      saved={promptSaved}
                    />
                  )}
                  {Object.hasOwn(files, step.promptFile) && (
                    <pre>{files[step.promptFile]}</pre>
                  )}
                </>
              ) : (
                <Expression
                  prompt
                  name="prompt"
                  value={step.prompt ?? ""}
                  error={promptError}
                  change={(prompt) => update({ prompt })}
                  options={options}
                />
              )}
            </>
          )}
        </>
      )}
      {tab === "Inputs" && step.typescript && (
        <ScriptInputs {...{ step, update, options }} />
      )}
      {tab === "Inputs" && !step.typescript && (
        <>
          <small>
            Map Workflow inputs, earlier outputs or literal values to this
            Step’s result. Use JSON for non-string values.
          </small>
          {!Object.keys(outputs.properties).length && (
            <p>Declare an output first.</p>
          )}
          {Object.entries(outputs.properties).map(([name, field]) => (
            <Mapping
              key={name}
              {...{ name, field, step, update, options }}
              error={error.includes(step.id + ".result." + name) ? error : ""}
            />
          ))}
        </>
      )}
      {tab === "Outputs" && (
        <Fields
          schema={outputs}
          kind="output"
          change={(outputs, removed) => {
            if (step.agent) return update({ outputs });
            if (step.typescript) return update({ outputs });
            const result = { ...step.result };
            if (removed) delete result[removed];
            update({ outputs, result });
          }}
        />
      )}
    </>
  );
}

function ReviewSetup({
  error,
  review,
  update,
}: {
  error: string;
  review: NonNullable<Step["review"]>;
  update: (patch: Partial<Step>) => void;
}) {
  const reviewers = review.reviewers;
  const change = (patch: Partial<typeof review>) =>
    update({ review: { ...review, ...patch } });
  return (
    <div className="ed-section">
      <b>Read-only review</b>
      {error && <span role="alert">{error}</span>}
      {(["repository", "base", "head", "strategy"] as const).map((key) => (
        <label key={key}>
          {
            {
              repository: "Repository",
              base: "Base commit",
              head: "Head commit",
              strategy: "Strategy",
            }[key]
          }
          <input
            name={key}
            list={key === "strategy" ? "review-strategies" : undefined}
            value={review[key]}
            onChange={(e) => change({ [key]: e.target.value })}
          />
        </label>
      ))}
      <datalist id="review-strategies">
        {reviewContract.inputs.properties.strategy.enum.map((value) => (
          <option key={value} value={value} />
        ))}
      </datalist>
      <b>Reviewers</b>
      {Array.isArray(reviewers) ? (
        <>
          <small>Assign two reviewers. Add a third for adjudication.</small>
          {reviewers.map((reviewer, index) => {
            const isObject =
              reviewer !== null &&
              typeof reviewer === "object" &&
              !Array.isArray(reviewer);
            const replace = (value: unknown) =>
              change({
                reviewers: reviewers.map((row, i) =>
                  i === index ? value : row,
                ),
              });
            const title = "Reviewer " + (index + 1);
            return (
              <details className="ed-reviewer" key={index}>
                <summary>
                  {isObject
                    ? (reviewer.id || title) +
                      " · " +
                      (reviewer.model || "Choose model")
                    : title + " · " + String(reviewer ?? "")}
                </summary>
                {isObject ? (
                  <>
                    {(
                      ["id", "area", "provider", "model", "effort"] as const
                    ).map((key) => (
                      <label key={key}>
                        {
                          {
                            id: "Reviewer ID",
                            area: "Focus area",
                            provider: "Provider",
                            model: "Model",
                            effort: "Reasoning effort",
                          }[key]
                        }
                        <input
                          name={"reviewer-" + index + "-" + key}
                          value={reviewer[key] ?? ""}
                          onChange={(e) =>
                            replace({ ...reviewer, [key]: e.target.value })
                          }
                        />
                      </label>
                    ))}
                  </>
                ) : (
                  <label>
                    Reviewer variable
                    <input
                      name={"reviewer-" + index}
                      value={String(reviewer ?? "")}
                      onChange={(e) => replace(e.target.value)}
                    />
                  </label>
                )}
                <button
                  onClick={() =>
                    change({
                      reviewers: reviewers.filter((_, i) => i !== index),
                    })
                  }
                >
                  Remove reviewer
                </button>
              </details>
            );
          })}
          {reviewers.length < 3 && (
            <button
              onClick={() =>
                change({
                  reviewers: [
                    ...reviewers,
                    {
                      id: "",
                      area: "",
                      provider: "codex",
                      model: "",
                      effort: "high",
                    },
                  ],
                })
              }
            >
              Add reviewer
            </button>
          )}
          {!reviewers.length && (
            <button
              onClick={() => change({ reviewers: "{{ inputs.reviewers }}" })}
            >
              Use a variable
            </button>
          )}
        </>
      ) : (
        <>
          <label>
            Reviewer list variable
            <input
              name="reviewers"
              value={String(reviewers)}
              onChange={(e) => change({ reviewers: e.target.value })}
            />
          </label>
          <button onClick={() => change({ reviewers: [] })}>
            Define reviewers here
          </button>
        </>
      )}
    </div>
  );
}
