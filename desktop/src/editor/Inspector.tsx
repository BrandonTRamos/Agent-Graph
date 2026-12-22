import { AgentFields, SharedPrompt } from "./Agent";
import { GitHubFields } from "./GitHub";
import { ScriptInputs, ScriptSetup } from "./TypeScript";
import { LoopSetup } from "./Composition";
import { CommandFields } from "./Command";
import { Routes } from "./Routes";
import { useId, useState } from "react";
import { Tabs, tabPanel } from "../Tabs";
import { Trash2 } from "lucide-react";
import { StepSymbol } from "./symbols";
import { editMetadata } from "./definition";
import reviewContract from "../../../service/src/run/review.contract.json";
import type { Definition, Step } from "./definition";
import { Expression, Fields, Mapping, variables } from "./Fields";
import type { Variable } from "./Fields";
import { KindSymbol } from "./symbols";
import { iconOf, modelName, providerName } from "../canvas/presentation";
import { reviewerIcon, strategyNames } from "./Reviewer";
import { fitReviewers, newReviewer, reviewerCount } from "./reviewers";

const kindLabels: Record<string, string> = {
  decision: "Review",
  codex: "Agent",
  claude: "Agent",
  agy: "Agent",
  agent: "Agent",
  github: "GitHub",
  deploy: "Deployment",
  script: "TypeScript",
  command: "Command",
  parallel: "Parallel",
  wait: "Wait",
  data: "Data",
};
const kindLabel = (step: Step) =>
  step.loop ? "Loop" : kindLabels[iconOf(step)];

export function Inspector({
  source,
  promptSaved,
  draft,
  step,
  update,
  files,
  error,
  remove,
  routing,
  selectReviewer,
  path,
}: {
  source: import("./definition").Source;
  promptSaved: (text: string) => void;
  draft: Definition;
  step: Step;
  update: (patch: Partial<Step>) => void;
  files: Record<string, string>;
  error: string;
  remove: () => void;
  routing: boolean;
  selectReviewer: (index: number) => void;
  // A Step in a Parallel path: where it runs and what it can read. It has
  // no routes, description or Markdown file.
  path?: { where: string; options: Variable[] };
}) {
  const [tab, setTab] = useState(routing && !path ? "Routes" : "Setup");
  const id = useId();
  const options = path?.options ?? variables(draft, step);
  const outputs = step.outputs ?? { type: "object", properties: {} };
  const promptError = error.includes(step.id + ".prompt") ? error : "";
  return (
    <>
      <div className="ed-row">
        <StepSymbol step={step} />
        <div>
          <b>{kindLabel(step)} Step</b>
          <small>{path ? path.where : step.id}</small>
        </div>
        <button aria-label="Remove Step" onClick={remove}>
          <Trash2 />
        </button>
      </div>
      <Tabs
        id={id}
        label="Step settings"
        className="ed-tabs"
        names={(step.result || step.typescript
          ? ["Setup", "Inputs", "Outputs", "Routes"]
          : step.agent
            ? ["Setup", "Outputs", "Routes"]
            : ["Setup", "Routes"]
        ).filter((t) => !path || t !== "Routes")}
        selected={tab}
        select={setTab}
      />
      <div {...tabPanel(id, tab)}>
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
            {!path && (
              <label>
                Description
                <textarea
                  name="stepSummary"
                  rows={3}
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
            )}
            {step.loop ? (
              <LoopSetup {...{ draft, step, update }} />
            ) : step.review ? (
              <ReviewSetup
                review={step.review}
                update={update}
                selectReviewer={selectReviewer}
                error={error.includes(step.id + ".review") ? error : ""}
              />
            ) : step.github ? (
              <GitHubFields step={step} update={update} />
            ) : step.typescript ? (
              <ScriptSetup {...{ step, update, files }} />
            ) : step.command ? (
              <CommandFields step={step} update={update} />
            ) : !step.result && !step.agent ? (
              <pre>{JSON.stringify(step.parallel, null, 2)}</pre>
            ) : (
              <>
                {step.agent ? (
                  <AgentFields {...{ draft, step, update }} inPath={!!path} />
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
                {path ? (
                  step.agent && (
                    <Expression
                      prompt
                      name="prompt"
                      value={step.prompt ?? ""}
                      error={promptError}
                      change={(prompt) => update({ prompt })}
                      options={options}
                    />
                  )
                ) : (
                  <>
                    <label>
                      Prompt
                      <select
                        value={
                          step.promptFile !== undefined ? "file" : "inline"
                        }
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
                            onChange={(e) =>
                              update({ promptFile: e.target.value })
                            }
                          />
                          {promptError && (
                            <span role="alert">{promptError}</span>
                          )}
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
      </div>
    </>
  );
}

function ReviewSetup({
  error,
  review,
  update,
  selectReviewer,
}: {
  error: string;
  review: NonNullable<Step["review"]>;
  update: (patch: Partial<Step>) => void;
  selectReviewer: (index: number) => void;
}) {
  const reviewers = review.reviewers;
  const change = (patch: Partial<typeof review>) =>
    update({ review: { ...review, ...patch } });
  return (
    <div className="ed-section">
      <b>Review rule</b>
      {error && <span role="alert">{error}</span>}
      <label>
        Decision rule
        <select
          name="strategy"
          value={review.strategy}
          onChange={(e) =>
            change({
              strategy: e.target.value,
              // The rule sets how many reviewers run.
              ...(Array.isArray(reviewers)
                ? { reviewers: fitReviewers(reviewers, e.target.value) }
                : {}),
            })
          }
        >
          {reviewContract.inputs.properties.strategy.enum.map((value) => (
            <option key={value} value={value}>
              {strategyNames[value] ?? value}
            </option>
          ))}
        </select>
      </label>
      {(["repository", "base", "head"] as const).map((key) => (
        <label key={key}>
          {
            {
              repository: "Repository",
              base: "Base commit",
              head: "Head commit",
            }[key]
          }
          <input
            name={key}
            value={review[key]}
            onChange={(e) => change({ [key]: e.target.value })}
          />
        </label>
      ))}
      <b>Reviewers</b>
      {Array.isArray(reviewers) ? (
        <>
          <small>
            {reviewerCount(review.strategy) === 3
              ? "Three reviewers; the third adjudicates."
              : "Two reviewers."}{" "}
            The decision rule sets how many. Select a reviewer on the canvas to
            edit it.
          </small>
          <div className="ed-reviewers">
            {reviewers.map((reviewer, index) => {
              const fields = (
                reviewer && typeof reviewer === "object" ? reviewer : {}
              ) as Record<string, unknown>;
              return (
                <button key={index} onClick={() => selectReviewer(index)}>
                  <KindSymbol
                    kind={reviewerIcon(String(fields.provider ?? ""))}
                  />
                  <span>
                    <b>{String(fields.id || "Reviewer " + (index + 1))}</b>
                    <small>
                      {providerName(String(fields.provider ?? ""))} ·{" "}
                      {modelName(String(fields.model ?? "")) || "Choose model"}
                    </small>
                  </span>
                </button>
              );
            })}
          </div>
          {reviewers.length < reviewerCount(review.strategy) && (
            <button
              onClick={() => {
                change({ reviewers: [...reviewers, newReviewer(reviewers)] });
                selectReviewer(reviewers.length);
              }}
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
