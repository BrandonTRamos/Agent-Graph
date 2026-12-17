import { AgentFields, SharedPrompt } from "./Agent";
import { GitHubFields } from "./GitHub";
import { ScriptInputs, ScriptSetup } from "./TypeScript";
import { CallSetup } from "./Composition";
import { CommandFields } from "./Command";
import { Routes } from "./Routes";
import { useState } from "react";
import { Bot, Terminal, Braces, Timer, Trash2 } from "lucide-react";
import type { Definition, Step } from "./definition";
import { Expression, Fields, Mapping, variables } from "./Fields";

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
}) {
  const [tab, setTab] = useState(routing ? "Routes" : "Setup");
  const options = variables(draft, step);
  const promptError = error.includes(step.id + ".prompt") ? error : "";
  return (
    <>
      <div className="ed-row">
        <span className="ed-symbol">
          {step.agent ? (
            <Bot />
          ) : step.command ? (
            <Terminal />
          ) : step.waitSeconds ? (
            <Timer />
          ) : (
            <Braces />
          )}
        </span>
        <div>
          <b>
            {step.loop
              ? "Loop"
              : step.subworkflow
                ? "Subworkflow"
                : step.agent
                  ? "Agent"
                  : step.github
                    ? "GitHub"
                    : step.typescript
                      ? step.profile === "deployment"
                        ? "Deployment"
                        : "TypeScript"
                      : step.command
                        ? "Command"
                        : step.parallel
                          ? "Parallel"
                          : step.waitSeconds
                            ? "Wait"
                            : "Data"}{" "}
            Step
          </b>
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
            <CallSetup {...{ draft, step, update, project: source.project }} />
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
          {!Object.keys(step.outputs.properties).length && (
            <p>Declare an output first.</p>
          )}
          {Object.entries(step.outputs.properties).map(([name, field]) => (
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
          schema={step.outputs}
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
