import type { Step, Schema, Field } from "./definition";

const identity = ["pull", "target", "base", "branch", "head"];
const fields: Record<string, string[]> = {
  readiness: [],
  prepareRelease: [],
  verifyRelease: ["mergeRevision", "timeoutSeconds"],
  readIssue: ["issue"],
  createIssue: ["title", "body"],
  updateIssue: ["issue", "title", "body"],
  publish: [
    "issue",
    "title",
    "body",
    ...identity.slice(1),
    "reviewedHead",
    "previousHead",
    "pull",
  ],
  updatePull: [...identity, "title", "body"],
  requestReviews: [...identity, "reviewers"],
  inspectPull: [...identity, "timeoutSeconds"],
  merge: [...identity, "reviewedHead"],
  verifyDeployment: ["mergeRevision", "environment", "timeoutSeconds"],
};

export interface GitHub {
  action: string;
  repository: string;
  [key: string]: string | number | string[] | undefined;
}

export function githubStep(
  action = "readiness",
  repository = "",
): Pick<Step, "github" | "profile" | "outputs"> {
  const properties: Schema["properties"] = {
    url: { type: "string" },
    repository: { type: "string" },
  };
  const add = (type: Field["type"], ...names: string[]) => {
    for (const name of names) properties[name] = { type };
  };
  if (action === "readiness") add("boolean", "ready", "canPush");
  else if (action === "prepareRelease") {
    add("string", "target", "base", "branch");
  } else if (action === "verifyRelease") {
    add("string", "status", "mergeRevision", "actions", "amplify");
    add("boolean", "timedOut");
  } else if (action === "verifyDeployment") {
    add("string", "mergeRevision", "environment", "status");
    add("boolean", "timedOut");
  } else if (action.endsWith("Issue")) {
    add("integer", "issue");
    add("string", "title", "body", "state");
  } else {
    add("integer", "pull");
    add("string", "head", "base", "branch", "target");

    if (action === "requestReviews") add("array", "reviewers");
    if (action === "inspectPull" || action === "merge") {
      add("string", "status");
      add("array", "checks", "reviews");
    }
    if (action === "merge") add("string", "mergeRevision");
  }
  return {
    github: { action, repository },
    profile: [
      "readiness",
      "readIssue",
      "inspectPull",
      "verifyDeployment",
      "verifyRelease",
    ].includes(action)
      ? "readOnly"
      : "maintainer",
    outputs: { type: "object", properties, required: Object.keys(properties) },
  };
}

export function GitHubFields({
  step,
  update,
}: {
  step: Step;
  update: (patch: Partial<Step>) => void;
}) {
  const config = step.github!;
  const change = (name: string, text: string) => {
    const value =
      name === "reviewers"
        ? text.split(",").map((v) => v.trim())
        : ["issue", "pull", "timeoutSeconds"].includes(name) &&
            /^\d+$/.test(text)
          ? Number(text)
          : text;
    update({ github: { ...config, [name]: text ? value : undefined } });
  };
  return (
    <>
      <label>
        GitHub operation
        <select
          value={config.action}
          onChange={(e) =>
            update(githubStep(e.target.value, config.repository))
          }
        >
          {Object.keys(fields).map((key) => (
            <option key={key} value={key}>
              {key}
            </option>
          ))}
        </select>
      </label>
      <small>Execution profile · {String(step.profile)}</small>
      <label>
        Repository
        <input
          name="githubRepository"
          placeholder="owner/repository"
          value={config.repository}
          onChange={(e) =>
            update({ github: { ...config, repository: e.target.value } })
          }
        />
      </label>
      {(fields[config.action] ?? []).map((name) => (
        <label key={name}>
          {name}
          <input
            name={`github-${name}`}
            value={String(config[name] ?? "")}
            placeholder={
              name === "reviewers"
                ? "Comma-separated logins"
                : name === "branch"
                  ? "agent-graph/…"
                  : "Value or {{reference}}"
            }
            onChange={(e) => change(name, e.target.value)}
          />
        </label>
      ))}
      <label>
        Human Approval Gate
        <input
          placeholder="Optional decision"
          value={step.approval ?? ""}
          onChange={(e) => update({ approval: e.target.value || undefined })}
        />
      </label>
    </>
  );
}
