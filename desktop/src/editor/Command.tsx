import type { Step } from "./definition";

export interface Command {
  argv: string[];
  cwd?: string;
  timeoutSeconds?: number;
  resolveEnvironment?: boolean;
  disposableOutputs?: string[];
  environment?: Record<string, string>;
}

interface CustomProfile {
  workspace: "readOnly" | "write";
  tools: string[];
  subprocesses: boolean;
  credentials: string[];
  network: boolean;
}
export type Profile = string | CustomProfile;

export function commandStep(): Pick<Step, "profile" | "command" | "outputs"> {
  return {
    profile: "readOnly",
    command: { argv: ["sh", "-ec", "pwd"], cwd: ".", timeoutSeconds: 300 },
    outputs: {
      type: "object",
      properties: {
        stdout: { type: "string" },
        stderr: { type: "string" },
        exitCode: { type: "integer" },
        durationMs: { type: "integer" },
        timedOut: { type: "boolean" },
      },
      required: ["stdout", "stderr", "exitCode", "durationMs", "timedOut"],
    },
  };
}

const tools = ["cat", "sleep", "ls", "grep", "wc", "mkdir", "cp", "touch"];
const profiles: Record<string, string> = {
  readOnly: "Read-only",
  developer: "Developer",
  maintainer: "Maintainer",
  deployment: "Deployment",
  custom: "Custom",
  fullAccess: "Full access",
};

export function CommandFields({
  step,
  update,
}: {
  step: Step;
  update: (patch: Partial<Step>) => void;
}) {
  const command = step.command!;
  const { argv, environment = {} } = command;
  const vars = Object.entries(environment);
  const custom = typeof step.profile === "object" ? step.profile : undefined;
  const change = (patch: Partial<Command>) =>
    update({ command: { ...command, ...patch } });
  const setVars = (values: string[][]) =>
    change({ environment: Object.fromEntries(values) });
  const profile = custom ? "custom" : String(step.profile);
  return (
    <>
      <label>
        Execution Profile
        <select
          name="commandProfile"
          value={profile}
          onChange={(e) =>
            update({
              profile:
                e.target.value === "custom"
                  ? {
                      workspace: "readOnly",
                      tools: ["ls"],
                      subprocesses: false,
                      network: false,
                      credentials: [],
                    }
                  : e.target.value,
            })
          }
        >
          {Object.entries(profiles).map(([value, label]) => (
            <option key={value} value={value}>
              {label}
            </option>
          ))}
        </select>
      </label>
      {profile === "fullAccess" ? (
        <p role="alert">
          Unrestricted Host files, network and credentials. A person must
          authorize access.
        </p>
      ) : ["maintainer", "deployment"].includes(profile) ? (
        <p role="alert">
          Blocked for Command Steps. For a scoped deployment, use a TypeScript
          Step with the Deployment profile.
        </p>
      ) : (
        <small>
          Private Workspace in a registered Project. No network or Host
          credentials.
        </small>
      )}
      {custom && (
        <>
          <label>
            Workspace access
            <select
              value={custom.workspace}
              onChange={(e) =>
                update({
                  profile: {
                    ...custom,
                    workspace:
                      e.target.value === "write" ? "write" : "readOnly",
                  },
                })
              }
            >
              <option value="readOnly">Read-only</option>
              <option value="write">Write</option>
            </select>
          </label>
          <small>
            Choose a listed executable directly. No shell or subprocesses.
          </small>
          <div className="command-tools">
            {tools.map((name) => (
              <label key={name}>
                <input
                  type="checkbox"
                  checked={custom.tools.includes(name)}
                  onChange={(e) =>
                    update({
                      profile: {
                        ...custom,
                        tools: e.target.checked
                          ? [...custom.tools, name]
                          : custom.tools.filter((t) => t !== name),
                      },
                    })
                  }
                />
                {name}
              </label>
            ))}
          </div>
          {(custom.network ||
            custom.subprocesses ||
            custom.credentials.length > 0 ||
            custom.tools.some((t) => !tools.includes(t))) && (
            <p role="alert">
              Unsupported custom profile. Edit the file or choose another
              profile.
            </p>
          )}
        </>
      )}
      {argv.map((arg, i) => (
        <div className="command-row" key={i}>
          <label>
            {i ? "Argument " + i : "Executable"}
            <textarea
              rows={i === 2 ? 3 : 1}
              name={"commandArgument" + i}
              value={arg}
              onChange={(e) =>
                change({
                  argv: argv.map((v, j) => (j === i ? e.target.value : v)),
                })
              }
            />
          </label>
          {i > 0 && (
            <button
              aria-label={"Remove argument " + i}
              onClick={() => change({ argv: argv.filter((_, j) => i !== j) })}
            >
              ×
            </button>
          )}
        </div>
      ))}
      <button onClick={() => change({ argv: [...argv, ""] })}>
        Add argument
      </button>
      <label>
        Working directory
        <input
          name="commandCwd"
          placeholder="."
          value={command.cwd ?? "."}
          onChange={(e) => change({ cwd: e.target.value })}
        />
      </label>
      <label>
        Timeout (seconds)
        <input
          name="commandTimeout"
          type="number"
          min={1}
          max={86400}
          value={command.timeoutSeconds ?? 300}
          onChange={(e) =>
            change({ timeoutSeconds: Number(e.target.value) || 0 })
          }
        />
      </label>
      <h3>Environment</h3>
      <small>
        Use public values only. They are saved in the Workflow and Run Snapshot.
      </small>
      <label>
        <input
          type="checkbox"
          checked={command.resolveEnvironment ?? false}
          onChange={(e) => change({ resolveEnvironment: e.target.checked })}
        />{" "}
        Resolve string references in AG_ variables
      </label>
      {vars.map(([key, value], i) => (
        <div className="command-row" key={i}>
          <label>
            Name
            <input
              name={"variableName" + i}
              value={key}
              onChange={(e) => {
                const next = e.target.value.toUpperCase();
                if (!Object.hasOwn(environment, next))
                  setVars(vars.map((v, j) => (i === j ? [next, value] : v)));
              }}
            />
          </label>
          <label>
            Value
            <input
              name={"variableValue" + i}
              value={value}
              onChange={(e) =>
                setVars(
                  vars.map((v, j) => (i === j ? [key, e.target.value] : v)),
                )
              }
            />
          </label>
          <button
            aria-label={"Remove variable " + key}
            onClick={() => setVars(vars.filter((_, j) => j !== i))}
          >
            ×
          </button>
        </div>
      ))}
      <button
        disabled={Object.hasOwn(environment, "")}
        onClick={() => setVars([...vars, ["", ""]])}
      >
        Add variable
      </button>
      <h3>Outputs</h3>
      <small>{Object.keys(step.outputs?.properties ?? {}).join(", ")}</small>
    </>
  );
}
