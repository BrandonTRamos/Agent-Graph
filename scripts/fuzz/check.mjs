import assert from "node:assert/strict";
import {
  insertAfter,
  removeStep,
  leadsTo,
  connect,
} from "../../desktop/src/editor/definition.ts";
import { atEvent } from "../../desktop/src/replayState.ts";
import { Recorder } from "../../desktop/test/runs.ts";
import fixture from "../../desktop/test/fixtures/empty-string.workflow.json" with { type: "json" };
import unreachable from "../../desktop/test/fixtures/unreachable.workflow.json" with { type: "json" };
import { observe } from "./rust.mjs";

function text(n) {
  return "🌱é\u0000中"
    .repeat(Math.ceil(n / 5))
    .slice(0, n)
    .toWellFormed();
}
function nested(n, d) {
  let value = text(n);
  while (d--) value = { items: [null, false, Number.MAX_SAFE_INTEGER, value] };
  return value;
}
function data(id, next) {
  return { id, result: {}, outputs: { type: "object", properties: {} }, next };
}

// The two arms of the fixture meet at a typed reader, after a variable
// length default arm. The expected path follows from the construction.
function graph([variant, length, n, d]) {
  const def = structuredClone(fixture);
  const [choose, left, right] = def.steps;
  const kind = Math.floor(variant / 2) % 3;
  const match = variant % 2 === 0;
  const inputs = { ok: match, text: text(n) };
  choose.outputs = {
    type: "object",
    properties: { value: { type: "string" } },
    required: ["value"],
  };
  choose.result = { value: "{{ inputs.text }}" };
  choose.metadata = { nested: nested(1, d) };
  if (kind === 0)
    choose.next[0].when = {
      ref: "steps.Choose.outputs.value",
      equals: match ? inputs.text : "!",
    };
  else {
    def.inputs.required = ["ok"];
    if (!match) delete inputs.text;
    choose.result.value = "fallback";
    choose.next[0].when =
      kind === 1
        ? { ref: "inputs.text", exists: true }
        : { ref: "inputs.text", equals: text(n), fallback: "!" };
  }
  left.next = [{ to: "Join" }];
  const chain = Array.from({ length }, (_, i) => "via" + i);
  right.next = [{ to: chain[0] ?? "Join" }];
  for (const [i, id] of chain.entries())
    def.steps.push(data(id, [{ to: chain[i + 1] ?? "Join" }]));
  def.steps.push({
    id: "Join",
    outputs: choose.outputs,
    result: { value: "{{ steps.Choose.outputs.value }}" },
  });
  return { def, inputs, match, chain };
}

function parsed(raw) {
  try {
    JSON.parse(raw);
    return true;
  } catch {
    return false;
  }
}

function persist(binary, raw, expected, inputs) {
  const r = observe(binary, { raw, inputs });
  property(r.parsed, parsed(raw), "JSON decision");
  property(r.valid, expected, "validation");
  property(r.written, expected, "save decision");
  if (expected) {
    property(r.consistent, true, "save reload");
    property(r.saved, JSON.parse(raw), "definition");
  } else property(r.unchanged, true, "partial write");
  return r.watch;
}

function edit(binary, recipe) {
  const { def, inputs, match, chain } = graph(recipe);
  const original = structuredClone(def.steps);
  const after = chain[recipe[3] - 1] ?? "Choose";
  const edited = insertAfter(def.steps, after, data("Inserted"));
  property(def.steps, original, "immutable edit");
  property(edited.length, original.length + 1, "insert count");
  for (const step of edited)
    property(leadsTo(edited, "Choose", step.id), true, "reachability");
  property(removeStep(edited, "Inserted"), original, "inverse edit");
  property(typeof removeStep(edited, "Choose"), "string", "live reference");
  property(typeof connect(edited, "Join", "Choose"), "string", "cycle");
  def.steps = edited;
  const path = ["Choose", ...(match ? ["Left"] : ["Right", ...chain]), "Join"];
  if (!match) path.splice(path.indexOf(after) + 1, 0, "Inserted");
  const raw = JSON.stringify(def);
  for (let i = 0; i < 2; i++) {
    const frame = persist(binary, raw, true, inputs);
    property(!!frame, true, "start");
    const {
      runs: [run],
      events,
    } = frame;
    property(run.snapshot.definition, def, "snapshot");
    property(run.status, "succeeded", "execution");
    property(
      events.filter((e) => e.kind === "stepSucceeded").map((e) => e.stepId),
      path,
      "route order",
    );
    property(
      run.steps.find((s) => s.id === "Join").attempts[0].outputs.value,
      recipe[0] < 2 ? inputs.text : "fallback",
      "reference",
    );
    prefixes(run, events);
  }
}

function input(binary, recipe) {
  const [v, , n] = recipe;
  const { def } = graph(recipe);
  const start = def.steps[0];
  const end = def.steps.at(-1);
  let raw;
  switch (v) {
    case 0:
      end.outputs = {
        type: "object",
        properties: { value: { type: "integer" } },
        required: ["value"],
      };
      break;
    case 1:
      raw = "";
      break;
    case 2:
      start.next[0].to = "Missing";
      break;
    case 3:
      end.next = [{ to: "Choose" }];
      break;
    case 4:
      raw = JSON.stringify(unreachable);
      break;
    case 5:
      end.result.value = "{{ steps.Missing.outputs.value }}";
      break;
    case 6:
      start.next[0].when = { ref: "inputs.ok", equals: "true" };
      break;
    case 7:
      raw = JSON.stringify(def).slice(0, -1 - n);
      break;
    case 8:
      raw = JSON.stringify(def).replace('"steps":', '"steps":!');
      break;
    case 9:
      def.steps = [];
      break;
    case 10:
      end.result.value = "{{ steps.Choose.outputs.value";
      break;
    case 11:
      end.id = "Choose";
      break;
    case 12:
      def.description = text(n);
      break;
  }
  persist(binary, raw ?? JSON.stringify(def), v === 12);
}

function prefixes(run, events) {
  const before = structuredClone(run);
  for (let cut = 0; cut <= events.length; cut++) {
    const prefix = events.slice(0, cut);
    const view = atEvent(run, prefix);
    property(
      view.status,
      prefix.some((e) => e.kind === "succeeded") ? "succeeded" : "running",
      "future status",
    );
    property(
      view.steps.map((s) => s.id),
      run.steps.map((s) => s.id),
      "snapshot steps",
    );
    if (!prefix.some((e) => e.kind === "succeeded"))
      property(view.finishedAt, null, "future end");
    for (const s of view.steps) {
      const known = prefix.filter((e) => e.stepId === s.id);
      const done = known.some((e) => e.kind === "stepSucceeded");
      const live = run.steps.find((step) => step.id === s.id).attempts[0];
      const attempt = s.attempts[0];
      property(
        attempt?.outputs,
        done ? live.outputs : undefined,
        "future output",
      );
      if (!done)
        property(attempt?.finishedAt == null, true, "future completion");
      const route = known.find((e) => e.kind === "routed");
      property(
        attempt?.routing,
        route ? (route.reason ?? "→ " + (route.to ?? "End")) : undefined,
        "future route",
      );
      if (!known.length) property(s.attempts.length, 0, "future attempt");
    }
  }
  property(run, before, "immutable replay");
}

function replay([v, length, n, d]) {
  const steps = Array.from({ length: length + 1 }, (_, i) => data("job" + i));
  const story = new Recorder(1, "Fuzz", { definition: { ...fixture, steps } });
  for (const [i, { id }] of steps.entries()) {
    story
      .start(id)
      .wait(v % 2)
      .finish([id], "succeeded", { id, value: nested(n, d) });
    if (v >= 2 && steps[i + 1])
      story.route([id], steps[i + 1].id, "known-" + id);
  }
  prefixes(story.run, story.events);
  // Restricted events and events for a Step outside this Snapshot must
  // not change the replayed Run, even at a shared timestamp.
  const event = story.events.at(-1);
  const hidden = [
    { ...event, seq: event.seq + 1, kind: "failed", visibility: "restricted" },
    { ...event, seq: event.seq + 2, kind: "cancelled", stepId: "absent" },
  ];
  property(
    atEvent(story.run, [...story.events, ...hidden]),
    atEvent(story.run, story.events),
    "unrelated events",
  );
}

function provider(binary, [v, length, n, d]) {
  const frame = {
    type: "result",
    subtype: "success",
    session_id: "sample",
    is_error: false,
    structured_output: {
      action: "finish",
      text: JSON.stringify({
        items: Array(length).fill(1),
        value: nested(n, d),
      }),
    },
  };
  let raw;
  switch (v) {
    case 1:
      delete frame.session_id;
      break;
    case 2:
      frame.is_error = true;
      break;
    case 3:
      frame.subtype = "failure";
      break;
    case 4:
      frame.type = "control_request";
      break;
    case 5:
      raw = JSON.stringify(frame).slice(0, -1);
      break;
    case 6:
      raw = "";
      break;
    case 7:
      raw = JSON.stringify(frame) + "{}";
      break;
    case 8:
      frame.structured_output.action = "execute";
      break;
    case 9:
      frame.structured_output.text = { value: nested(n, d) };
      break;
  }
  raw ??= JSON.stringify(frame);
  const r = observe(binary, { provider: raw });
  property(r.parsed, parsed(raw), "provider JSON");
  property(r.accepted, v === 0, "provider result");
}

const checks = {
  graph: edit,
  input,
  provider,
  replay: (_, r) => replay(r),
};

const validation = ["JSON decision", "validation", "save decision"];
const saved = ["save reload", "definition"];
const replayProperties = [
  "future status",
  "future end",
  "snapshot steps",
  "future output",
  "future completion",
  "future route",
  "future attempt",
  "immutable replay",
];
const required = {
  graph: [
    ...validation,
    ...saved,
    ...replayProperties,
    "immutable edit",
    "insert count",
    "reachability",
    "inverse edit",
    "live reference",
    "cycle",
    "start",
    "snapshot",
    "execution",
    "route order",
    "reference",
  ],
  replay: [...replayProperties, "unrelated events"],
  provider: ["provider JSON", "provider result"],
  input: validation,
};
const observed = new Set();
function property(actual, expected, label) {
  assert.deepEqual(actual, expected, label);
  observed.add(label);
}
export function check(target, binary, recipe) {
  observed.clear();
  checks[target](binary, recipe);
  const properties =
    target === "input"
      ? [...validation, ...(recipe[0] === 12 ? saved : ["partial write"])]
      : required[target];
  if (properties.some((p) => !observed.has(p))) throw Error("missing property");
}
