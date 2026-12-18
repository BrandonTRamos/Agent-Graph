import { useRef, useState } from "react";
import { Braces, Plus, Trash2 } from "lucide-react";
import { allSteps } from "./definition";
import { routesOf } from "../canvas/presentation";
import type { Definition, Field, Schema, Step } from "./definition";

const types: Field["type"][] = [
  "string",
  "integer",
  "number",
  "boolean",
  "object",
  "array",
];

export function Fields({
  schema,
  kind,
  change,
}: {
  schema: Schema;
  kind: "input" | "output";
  change: (schema: Schema, removed?: string) => void;
}) {
  const [name, setName] = useState("");
  const [type, setType] = useState<Field["type"]>("string");
  const error = !name
    ? ""
    : Object.hasOwn(schema.properties, name)
      ? "Already declared"
      : !/^[a-zA-Z_][a-zA-Z0-9_-]*$/.test(name)
        ? "Start with a letter or _. Use letters, numbers, _ and -."
        : "";
  const required = schema.required ?? [];
  const options = types.map((t) => (
    <option key={t} value={t}>
      {t}
    </option>
  ));
  return (
    <>
      {Object.entries(schema.properties).map(([key, field]) => (
        <div key={key} className="ed-field">
          <div className="ed-row">
            <b>{key}</b>
            <button
              aria-label={"Remove " + key}
              onClick={() => {
                const properties = { ...schema.properties };
                delete properties[key];
                change(
                  {
                    ...schema,
                    properties,
                    required: required.filter((x) => x !== key),
                  },
                  key,
                );
              }}
            >
              <Trash2 />
            </button>
          </div>
          <div className="ed-row">
            <select
              aria-label={key + " type"}
              value={field.type}
              onChange={(e) =>
                change({
                  ...schema,
                  properties: {
                    ...schema.properties,
                    [key]: { ...field, type: e.target.value as Field["type"] },
                  },
                })
              }
            >
              {options}
            </select>
            <label className="ed-check">
              <input
                type="checkbox"
                checked={required.includes(key)}
                onChange={(e) =>
                  change({
                    ...schema,
                    required: e.target.checked
                      ? [...required, key]
                      : required.filter((x) => x !== key),
                  })
                }
              />
              Required
            </label>
          </div>
        </div>
      ))}
      <label>
        New {kind}
        <input
          name="fieldName"
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder="Field name"
          aria-invalid={!!error}
        />
        {error && <span role="alert">{error}</span>}
      </label>
      <div className="ed-row">
        <select
          name="fieldType"
          aria-label={"New " + kind + " type"}
          value={type}
          onChange={(e) => setType(e.target.value as Field["type"])}
        >
          {options}
        </select>
        <button
          disabled={!name || !!error}
          onClick={() => {
            change({
              ...schema,
              properties: { ...schema.properties, [name]: { type } },
              required: [...required, name],
            });
            setName("");
          }}
        >
          <Plus />
          Add {kind}
        </button>
      </div>
    </>
  );
}

export type Variable = { path: string; type: Field["type"] };

// Walk incoming connections, not array order. The service checks whether
// an upstream value is guaranteed on every path or needs a fallback.
export function variables(draft: Definition, step: Step, includeSelf = false) {
  const incoming = new Map<string, Step[]>();
  for (const s of allSteps(draft.steps))
    for (const edge of routesOf(s)) {
      const list = incoming.get(edge.to) ?? [];
      list.push(s);
      incoming.set(edge.to, list);
    }
  // A Loop body starts where the Loop is reached.
  const enclosing = new Map<string, Step>();
  for (const s of allSteps(draft.steps))
    for (const inner of s.loop?.steps ?? []) enclosing.set(inner.id, s);
  const seen = new Set([step]);
  const result: Variable[] = [];
  function collect(schema: Schema | undefined, prefix: string) {
    for (const [key, field] of Object.entries(schema?.properties ?? {}))
      result.push({ path: prefix + "." + key, type: field.type });
  }
  collect(draft.inputs, "inputs");
  for (const current of seen) {
    if (current !== step || includeSelf)
      collect(current.outputs, "steps." + current.id + ".outputs");
    // Steps after an inline Loop read its body Steps directly.
    for (const inner of allSteps(current.loop?.steps ?? []))
      collect(inner.outputs, "steps." + inner.id + ".outputs");
    for (const prev of incoming.get(current.id) ?? []) seen.add(prev);
    const loop = enclosing.get(current.id);
    if (loop && !(incoming.get(current.id) ?? []).length)
      for (const prev of incoming.get(loop.id) ?? [])
        if (!allSteps(loop.loop!.steps).includes(prev)) seen.add(prev);
  }
  result.push(
    { path: "loop.index", type: "integer" },
    { path: "loop.history", type: "array" },
  );
  for (const s of allSteps(draft.steps))
    collect(s.outputs, "loop.previous." + s.id + ".outputs");
  return result;
}

// What a path Step of a Parallel can read: what the Parallel Step can,
// the collection item, and the outputs of earlier Steps in its path.
export function pathVariables(
  draft: Definition,
  parallel: Step,
  lane: Step[],
  step: Step,
): Variable[] {
  const earlier = lane.slice(0, lane.indexOf(step));
  return [
    ...variables(draft, parallel),
    ...((parallel.parallel as { collection?: string }).collection
      ? [{ path: "item", type: "object" as const }]
      : []),
    ...earlier.flatMap((s) =>
      Object.entries(s.outputs?.properties ?? {}).map(([key, field]) => ({
        path: "path." + s.id + ".outputs." + key,
        type: field.type,
      })),
    ),
  ];
}

export function Expression({
  name,
  value,
  options,
  change,
  error,
  prompt = false,
}: {
  name: string;
  value: string;
  options: Variable[];
  change: (value: string) => void;
  error?: string;
  prompt?: boolean;
}) {
  const [query, search] = useState<string>();
  const text = useRef<HTMLTextAreaElement>(null);
  const matches = options.filter((v) =>
    v.path.toLowerCase().includes(query?.toLowerCase() ?? ""),
  );
  function insert(path: string) {
    const field = text.current!;
    const end = field.selectionEnd;
    const before = value.slice(0, field.selectionStart);
    const start = before.replace(/\{\{\s*[\w.-]*$/, "");
    const prefix = (prompt ? start : "") + "{{ " + path + " }}";
    const suffix = prompt ? value.slice(end) : "";
    change(prefix + suffix);
    search(undefined);
    field.focus();
    requestAnimationFrame(() =>
      field.setSelectionRange(prefix.length, prefix.length),
    );
  }
  return (
    <div className="ed-expression">
      <textarea
        name={name}
        aria-label={prompt ? "Prompt" : name}
        rows={prompt ? 5 : 2}
        ref={text}
        value={value}
        aria-invalid={!!error}
        onChange={(e) => {
          const { value, selectionStart } = e.target;
          change(value);
          search(
            value.slice(0, selectionStart).match(/\{\{\s*([\w.-]*)$/)?.[1],
          );
        }}
        onKeyDown={(e) => {
          if (e.key === "Escape") search(undefined);
          if (e.key === "Enter" && query !== undefined && matches.length) {
            e.preventDefault();
            insert(matches[0].path);
          }
        }}
      />
      <button
        aria-label={"Choose " + name + " variable"}
        onClick={() => search(query === undefined ? "" : undefined)}
      >
        <Braces /> Insert variable
      </button>
      {query !== undefined && (
        <div className="ed-picker">
          <input
            aria-label="Filter variables"
            value={query}
            placeholder="Filter variables"
            onChange={(e) => search(e.target.value)}
          />
          {!matches.length && <small>No matching variables</small>}
          {matches.map(({ path, type }) => (
            <button key={path} onClick={() => insert(path)}>
              {path} <small>{type}</small>
            </button>
          ))}
        </div>
      )}
      {error && <span role="alert">{error}</span>}
    </div>
  );
}

export function parseValue(raw: string, type?: Field["type"]) {
  if (type === "string" || raw.startsWith("{{")) return raw;
  try {
    return JSON.parse(raw);
  } catch {
    return raw;
  }
}

function valueError(value: unknown, field: Field, required: boolean) {
  if (value === undefined) return required ? "Enter a value or reference" : "";
  if (typeof value === "string" && value.startsWith("{{")) return "";
  const valid =
    field.type === "integer"
      ? Number.isInteger(value)
      : field.type === "array"
        ? Array.isArray(value)
        : typeof value === field.type &&
          !Array.isArray(value) &&
          value !== null;
  return valid ? "" : "Expected " + field.type + " or a reference";
}

export function inputError(step: Step) {
  if (!step.result || !step.outputs) return;
  for (const [key, field] of Object.entries(step.outputs.properties)) {
    const error = valueError(
      Object.hasOwn(step.result, key) ? step.result[key] : undefined,
      field,
      step.outputs.required?.includes(key) ?? false,
    );
    if (error) return "Step " + step.id + ".result." + key + ": " + error;
  }
}

// Keep partial JSON text while typing; the definition always carries the
// latest value so changing tabs cannot submit an earlier, valid mapping.
export function Mapping({
  name,
  field,
  step,
  update,
  options,
  error,
}: {
  name: string;
  field: Field;
  step: Step;
  update: (patch: Partial<Step>) => void;
  options: Variable[];
  error?: string;
}) {
  const value =
    step.result && Object.hasOwn(step.result, name)
      ? step.result[name]
      : undefined;
  const [raw, setRaw] = useState(() =>
    typeof value === "string" ? value : (JSON.stringify(value) ?? ""),
  );
  const required = step.outputs?.required?.includes(name) ?? false;
  return (
    <div className="ed-field">
      <b>
        {name}
        {required ? " *" : ""}
      </b>{" "}
      <small>{field.type}</small>
      <Expression
        name={name}
        value={raw}
        options={options.filter(
          (v) =>
            v.type === field.type ||
            (field.type === "number" && v.type === "integer"),
        )}
        error={error || valueError(value, field, required)}
        change={(text) => {
          setRaw(text);
          const result = {
            ...step.result,
            [name]: parseValue(text, field.type),
          };
          if (!required && !text) delete result[name];
          update({ result });
        }}
      />
    </div>
  );
}
