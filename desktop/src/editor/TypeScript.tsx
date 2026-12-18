import type { Step } from "./definition";
import { Fields, Mapping, type variables } from "./Fields";

interface Props {
  step: Step;
  update: (patch: Partial<Step>) => void;
}

export const starter = `export default function run(inputs) {
  return {};
}
`;

export function ScriptSetup({
  step,
  update,
  files,
}: Props & { files: Record<string, string> }) {
  const config = step.typescript!;
  const path = step.scriptFile ?? "";
  // A Step holds its source inline or names a file, never both.
  const inline = step.script !== undefined;
  return (
    <>
      <label>
        Source
        <select
          name="scriptSource"
          value={inline ? "inline" : "file"}
          onChange={(e) =>
            update(
              e.target.value === "inline"
                ? {
                    script: Object.hasOwn(files, path) ? files[path] : starter,
                    scriptFile: undefined,
                  }
                : { scriptFile: "", script: undefined },
            )
          }
        >
          <option value="inline">In this Workflow</option>
          <option value="file">TypeScript file</option>
        </select>
      </label>
      {inline ? (
        <label>
          TypeScript source
          <textarea
            name="script"
            rows={10}
            spellCheck={false}
            value={step.script}
            onChange={(e) => update({ script: e.target.value })}
          />
        </label>
      ) : (
        <label>
          TypeScript file
          <input
            name="scriptFile"
            placeholder="scripts/transform.ts"
            value={path}
            onChange={(e) => update({ scriptFile: e.target.value })}
          />
        </label>
      )}
      <small>
        {inline ? "" : "Relative to the Workflow. "}Export a default function
        that accepts the mapped inputs and returns a JSON object.
      </small>
      {!inline && Object.hasOwn(files, path) && <pre>{files[path]}</pre>}
      <label>
        Execution Profile
        <select
          name="scriptProfile"
          value={String(step.profile)}
          onChange={(e) => {
            const profile = e.target.value;
            const deploy = profile === "deployment";
            const schema = config.inputSchema;
            update({
              profile,
              typescript: {
                ...config,
                target: deploy ? "" : undefined,
                inputSchema:
                  deploy && !Object.hasOwn(schema.properties, "revision")
                    ? {
                        ...schema,
                        properties: {
                          ...schema.properties,
                          revision: { type: "string" },
                        },
                        required: [...(schema.required ?? []), "revision"],
                      }
                    : schema,
              },
            });
          }}
        >
          <option value="readOnly">Read-only</option>
          <option value="deployment">Deployment</option>
        </select>
      </label>
      {step.profile === "deployment" && (
        <>
          <label>
            Deployment target
            <input
              name="scriptTarget"
              value={config.target ?? ""}
              onChange={(e) =>
                update({ typescript: { ...config, target: e.target.value } })
              }
            />
          </label>
          <small>
            Map revision under Inputs. After human approval, the Host broker
            sends the validated result to this target. The script never receives
            the credential.
          </small>
        </>
      )}
      <label>
        Timeout (seconds)
        <input
          name="scriptTimeout"
          type="number"
          min={1}
          max={86400}
          value={config.timeoutSeconds ?? 300}
          onChange={(e) =>
            update({
              typescript: { ...config, timeoutSeconds: Number(e.target.value) },
            })
          }
        />
      </label>
      <small>
        Only this file, Node built-ins and mapped values are available. No
        Workspace, subprocesses or network.
      </small>
    </>
  );
}

export function ScriptInputs({
  step,
  update,
  options,
}: Props & { options: ReturnType<typeof variables> }) {
  const config = step.typescript!;
  return (
    <>
      <Fields
        kind="input"
        schema={config.inputSchema}
        change={(inputSchema, removed) => {
          const inputs = { ...config.inputs };
          if (removed) delete inputs[removed];
          update({ typescript: { ...config, inputSchema, inputs } });
        }}
      />
      {Object.entries(config.inputSchema.properties).map(([name, field]) => (
        <Mapping
          key={name}
          name={name}
          field={field}
          options={options}
          step={{ ...step, outputs: config.inputSchema, result: config.inputs }}
          update={({ result }) =>
            update({ typescript: { ...config, inputs: result! } })
          }
        />
      ))}
    </>
  );
}
