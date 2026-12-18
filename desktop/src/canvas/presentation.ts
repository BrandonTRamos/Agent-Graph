// Derive the picture a person reads from a Workflow definition. This module
// is pure: no React, no service calls and no saved positions. The same
// definition always produces the same cards, edges, tags and coordinates.
// Sizes, gaps and curves follow docs/design/workflow-editor.html.
import type { Definition, Route, Step } from "../editor/definition";

export interface Point {
  x: number;
  y: number;
}

export interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}

export type Icon =
  | "start"
  | "codex"
  | "claude"
  | "agy"
  | "agent"
  | "command"
  | "github"
  | "decision"
  | "script"
  | "deploy"
  | "wait"
  | "data"
  | "parallel";

export interface Card extends Box {
  // Selection key: the Step ID, `step:reviewer:i` or `:start`.
  id: string;
  // The Step this card edits. Empty for the start pill.
  step: string;
  role: "start" | "step" | "reviewer" | "decision" | "parallel" | "path";
  reviewer?: number;
  icon: Icon;
  title: string;
  subtitle: string;
  // Enclosing Loop IDs, innermost last.
  loops: string[];
  // One card stands for every item of a collection.
  stacked: boolean;
  approval: boolean;
  // Draws a return port on the right edge.
  side: boolean;
}

export interface Label extends Box {
  text: string;
  tone: "good" | "plain";
}

export interface Edge {
  id: string;
  from: string;
  to: string;
  // The Step whose route or order this edge draws.
  step: string;
  kind: "plain" | "fork" | "good" | "return";
  path: string;
  points: Point[];
  label?: Label;
}

export interface Tag extends Box {
  loop: string;
  text: string;
}

export interface Picture {
  cards: Card[];
  edges: Edge[];
  tags: Tag[];
  bounds: Box;
}

// Geometry from the mockup.
export const CARD_HEIGHT = 62;
export const START_HEIGHT = 38;
const CARD_WIDTH = 217;
const SIBLING_WIDTH = 172;
const START_WIDTH = 170;
const SIBLING_GAP = 26;
const ROW_GAP = 38;
const FORK_GAP = 51;
const START_GAP = 35;
const RAIL_GAP = 18;
const MAX_WIDTH = 360;

// Approximate advance widths of Arial and Liberation Sans, the fonts the
// desktop falls back to, in thousandths of an em for ASCII 32 to 126. A
// small margin covers wider system fonts.
const REGULAR =
  "278,278,355,556,556,889,667,191,333,333,389,584,278,333,278,278,556,556,556,556,556,556,556,556,556,556,278,278,584,584,584,556,1015,667,667,722,722,667,611,778,722,278,500,667,556,833,722,778,667,778,722,667,611,722,667,944,667,667,611,278,278,278,469,556,333,556,556,500,556,556,278,556,556,222,222,500,222,833,556,556,556,556,333,500,278,556,500,722,500,500,500,334,260,334,584"
    .split(",")
    .map(Number);
const BOLD =
  "278,333,474,556,556,889,722,238,333,333,389,584,278,333,278,278,556,556,556,556,556,556,556,556,556,556,333,333,584,584,584,611,975,722,722,722,722,667,611,778,722,278,556,722,611,833,722,778,667,778,722,667,611,722,667,944,667,667,611,333,278,333,584,556,333,556,611,556,611,556,333,611,611,278,278,556,278,889,611,611,611,611,389,556,333,611,556,778,556,556,500,389,280,389,584"
    .split(",")
    .map(Number);

export function textWidth(text: string, size: number, bold = false) {
  const table = bold ? BOLD : REGULAR;
  let units = 0;
  for (const char of text) {
    const code = char.codePointAt(0)!;
    units +=
      code >= 32 && code <= 126
        ? table[code - 32]
        : char === "·"
          ? 278
          : char === "×"
            ? 584
            : 700;
  }
  return (units / 1000) * size * 1.08;
}

// The text column of a card: padding, icon, gap and border around it.
const CARD_CHROME = 12 * 2 + 31 + 10 + 2;
const APPROVAL_CHROME = 22;
export const TITLE_SIZE = 13;
export const SUBTITLE_SIZE = 11;
const TAG_SIZE = 10.5;
const LABEL_SIZE = 10.5;

export function textSpace(card: Pick<Card, "width" | "approval" | "role">) {
  if (card.role === "start") return card.width - 24 - 16 - 7 - 2;
  return card.width - CARD_CHROME - (card.approval ? APPROVAL_CHROME : 0);
}

function neededWidth(card: Card) {
  const text = Math.max(
    textWidth(card.title, TITLE_SIZE, true),
    textWidth(card.subtitle, SUBTITLE_SIZE),
  );
  if (card.role === "start") return Math.ceil(text + 24 + 16 + 7 + 2);
  return Math.ceil(
    text + CARD_CHROME + (card.approval ? APPROVAL_CHROME : 0) + 4,
  );
}

// ---------------------------------------------------------------------------
// Words on the cards

function words(text: string) {
  const spaced = text
    .replace(/([a-z0-9])([A-Z])/g, "$1 $2")
    .replace(/[_-]+/g, " ")
    .trim()
    .toLowerCase();
  return spaced.charAt(0).toUpperCase() + spaced.slice(1);
}

const providers: Record<string, string> = {
  codex: "Codex",
  claude: "Claude",
  agy: "Antigravity",
};

export function providerName(provider: string) {
  return (
    providers[provider] ??
    (provider ? provider.charAt(0).toUpperCase() + provider.slice(1) : "Agent")
  );
}

// claude-sonnet-4-5 reads "Sonnet 4.5", gpt-6.3-astra reads "GPT-6.3 Astra".
export function modelName(model: string) {
  if (!model) return "";
  const parts = model.replace(/^claude-/, "").split("-");
  const out: string[] = [];
  for (const part of parts) {
    const previous = out.at(-1);
    if (/^\d+(\.\d+)*$/.test(part) && previous !== undefined) {
      if (/\d$/.test(previous)) out[out.length - 1] = previous + "." + part;
      else if (/^GPT$/.test(previous))
        out[out.length - 1] = previous + "-" + part;
      else out.push(part);
    } else if (part.toLowerCase() === "gpt") out.push("GPT");
    else out.push(part.charAt(0).toUpperCase() + part.slice(1));
  }
  return out.join(" ");
}

function reference(text: string) {
  const match = /^\s*\{\{\s*([^}?]+?)\s*(\?\?[^}]*)?\}\}\s*$/.exec(text);
  return match ? match[1] : undefined;
}

const shells = new Set(["sh", "bash", "zsh", "dash"]);
const guard =
  /^(#|test\b|\[|export\b|set\b|local\b|if\b|then\b|else\b|elif\b|fi\b|\}|\{|exit\b|echo\b|mkdir\b|cp\b|cd\b|true\b|[A-Za-z_][A-Za-z0-9_]*=)/;

// What a person would type: the last real command of a shell script,
// without guards, exports and error handling.
export function commandText(command: NonNullable<Step["command"]>) {
  const argv = command.argv ?? [];
  if (!argv.length) return "Command";
  const env = command.environment ?? {};
  const script =
    shells.has(argv[0]) && argv.length >= 3 && /^-\w*c$/.test(argv[1])
      ? argv[2]
      : undefined;
  if (script === undefined)
    return argv.map((a) => (/\s/.test(a) ? JSON.stringify(a) : a)).join(" ");
  const lines = script
    .split("\n")
    .map((line) =>
      line
        .replace(/\s+\|\|.*$/, "")
        .replace(/\s*(&&|;|\\)\s*$/, "")
        .replace(/^exec\s+/, "")
        .trim(),
    )
    .filter((line) => line && !guard.test(line));
  let text = lines.at(-1);
  if (!text) return "Shell script";
  // `sh -ec "$AG_COMMAND"` runs whatever the variable holds.
  const nested = /^(?:sh|bash)\s+-\w*c\s+"?\$\{?([A-Z_][A-Z0-9_]*)\}?"?$/.exec(
    text,
  );
  if (nested) {
    const value = env[nested[1]] ?? "$" + nested[1];
    text = reference(value) ?? value;
  }
  return text;
}

function literal(value: unknown) {
  return typeof value === "string" && value && !value.includes("{{")
    ? value
    : undefined;
}

function githubSubtitle(github: NonNullable<Step["github"]>) {
  const fields = github as unknown as Record<string, unknown>;
  const target = literal(fields.target);
  if (target) return "GitHub · " + target;
  const repository = literal(fields.repository);
  if (repository) return "GitHub · " + repository.split("/").pop();
  return "GitHub";
}

function strategyName(strategy: string) {
  return strategy ? words(strategy) : "Review";
}

function plural(count: number, one: string) {
  return count + " " + one + (count === 1 ? "" : "s");
}

export function iconOf(step: Step): Icon {
  if (step.review) return "decision";
  if (step.agent)
    return (
      (["codex", "claude", "agy"] as const).find(
        (p) => p === step.agent!.provider,
      ) ?? "agent"
    );
  if (step.github) return "github";
  if (step.typescript || step.scriptFile)
    return step.profile === "deployment" || step.typescript?.target
      ? "deploy"
      : "script";
  if (step.command) return "command";
  if (step.parallel) return "parallel";
  if (step.waitSeconds != null) return "wait";
  return "data";
}

export function subtitleOf(step: Step): string {
  if (step.review) {
    const reviewers = step.review.reviewers;
    return (
      strategyName(step.review.strategy) +
      " · " +
      (Array.isArray(reviewers)
        ? plural(reviewers.length, "input")
        : (reference(String(reviewers)) ?? "inputs"))
    );
  }
  if (step.agent) {
    const name = providerName(step.agent.provider);
    if (step.profile === "readOnly") return name + " · Read-only";
    const model = modelName(step.agent.model);
    return model ? name + " · " + model : name;
  }
  if (step.github) return githubSubtitle(step.github);
  if (step.typescript || step.scriptFile)
    return iconOf(step) === "deploy" ? "Deploy" : "Script";
  if (step.command) return commandText(step.command);
  if (step.parallel) {
    const parallel = step.parallel as Record<string, unknown>;
    const limit =
      typeof parallel.concurrency === "number"
        ? " · " + parallel.concurrency + " at a time"
        : "";
    return (parallel.collection ? "For each" : "Parallel") + limit;
  }
  if (step.waitSeconds != null) return "Wait · " + step.waitSeconds + " s";
  return "Data";
}

// A pill named after the first Trigger event.
export function startName(definition: Definition) {
  const trigger = definition.triggers?.[0];
  if (!trigger) return "Manual start";
  const filter = (trigger.filter ?? {}) as Record<string, unknown>;
  switch (trigger.kind) {
    case "github": {
      const type = String(filter.type ?? "").replace(/Event$/, "");
      const action = filter["payload.action"];
      if (type === "WorkflowRun") return "CI finished";
      if (!type) return "GitHub event";
      return words(type) + (typeof action === "string" ? " " + action : "");
    }
    case "schedule": {
      const seconds = trigger.everySeconds ?? 0;
      return seconds % 3600 === 0
        ? "Every " + seconds / 3600 + " h"
        : seconds % 60 === 0
          ? "Every " + seconds / 60 + " min"
          : "Every " + seconds + " s";
    }
    case "workflow":
      return "After " + (trigger.file ?? "").replace(/\.workflow\.json$/, "");
    default:
      return words(trigger.id);
  }
}

function reviewerTitles(reviewers: unknown[]) {
  const provider = (r: unknown) =>
    r && typeof r === "object"
      ? String((r as Record<string, unknown>).provider ?? "")
      : "";
  const counts = new Map<string, number>();
  for (const r of reviewers)
    counts.set(provider(r), (counts.get(provider(r)) ?? 0) + 1);
  return reviewers.map((r, i) => {
    const fields = (r && typeof r === "object" ? r : {}) as Record<
      string,
      unknown
    >;
    const p = provider(r);
    if (p && counts.get(p) === 1) return providerName(p) + " review";
    const id = typeof fields.id === "string" && fields.id ? fields.id : "";
    return id ? words(id) + " review" : "Reviewer " + (i + 1);
  });
}

// ---------------------------------------------------------------------------
// Routes and labels

export interface Hop extends Route {
  fallbackKind?: string;
}

// Ordered routes of a Step, followed by fallbacks.
export function routesOf(step: Step): Hop[] {
  const hops: Hop[] = [...(step.next ?? [])];
  if (step.loop?.fallback)
    hops.push({ to: step.loop.fallback, fallbackKind: "loop" });
  for (const [category, policy] of Object.entries(step.recovery ?? {}))
    if (policy.fallback)
      hops.push({ to: policy.fallback, fallbackKind: category });
  return hops;
}

export function isConditional(hop: Hop) {
  return !!hop.when || !!hop.fallbackKind;
}

function valueText(value: unknown) {
  return typeof value === "string" ? words(value) : JSON.stringify(value);
}

export function routeLabel(hop: Hop) {
  const label = hop.metadata?.label;
  if (typeof label === "string" && label.trim()) return label.trim();
  if (hop.fallbackKind === "loop") return "At limit";
  if (hop.fallbackKind) return "On " + words(hop.fallbackKind).toLowerCase();
  const when = hop.when;
  if (!when) return "";
  const field = words(when.ref.split(".").pop() ?? when.ref);
  if (when.exists) return field + " present";
  if (when.equals === true) return field;
  if (when.equals === false) return "Not " + field.toLowerCase();
  if (typeof when.equals === "string") return valueText(when.equals);
  return field + " " + valueText(when.equals);
}

const positive =
  /^(approved?|pass(ed)?|succe(ss|ssful|eded)|ready|ok|yes|merged|green)\b/i;
function toneOf(hop: Hop, text: string): "good" | "plain" {
  if (hop.fallbackKind) return "plain";
  if (hop.when?.equals === true && !hop.metadata?.label) return "good";
  return positive.test(text) ? "good" : "plain";
}

// ---------------------------------------------------------------------------
// Paths

class Path {
  parts: string[] = [];
  points: Point[] = [];
  private at: Point = { x: 0, y: 0 };
  move(x: number, y: number) {
    this.parts.push("M" + r(x) + " " + r(y));
    this.at = { x, y };
    this.points.push(this.at);
    return this;
  }
  private sample(fn: (t: number) => Point, length: number) {
    const steps = Math.max(2, Math.ceil(length / 4));
    for (let i = 1; i <= steps; i++) this.points.push(fn(i / steps));
  }
  line(x: number, y: number) {
    const a = this.at;
    this.parts.push("L" + r(x) + " " + r(y));
    this.sample(
      (t) => ({ x: a.x + (x - a.x) * t, y: a.y + (y - a.y) * t }),
      Math.hypot(x - a.x, y - a.y),
    );
    this.at = { x, y };
    return this;
  }
  quad(cx: number, cy: number, x: number, y: number) {
    const a = this.at;
    this.parts.push("Q" + r(cx) + " " + r(cy) + " " + r(x) + " " + r(y));
    this.sample(
      (t) => ({
        x: (1 - t) ** 2 * a.x + 2 * (1 - t) * t * cx + t * t * x,
        y: (1 - t) ** 2 * a.y + 2 * (1 - t) * t * cy + t * t * y,
      }),
      Math.hypot(cx - a.x, cy - a.y) + Math.hypot(x - cx, y - cy),
    );
    this.at = { x, y };
    return this;
  }
  cubic(c1: Point, c2: Point, x: number, y: number) {
    const a = this.at;
    this.parts.push("C" + [c1.x, c1.y, c2.x, c2.y, x, y].map(r).join(" "));
    const at = (p0: number, p1: number, p2: number, p3: number, t: number) =>
      (1 - t) ** 3 * p0 +
      3 * (1 - t) ** 2 * t * p1 +
      3 * (1 - t) * t * t * p2 +
      t ** 3 * p3;
    this.sample(
      (t) => ({ x: at(a.x, c1.x, c2.x, x, t), y: at(a.y, c1.y, c2.y, y, t) }),
      Math.hypot(c1.x - a.x, c1.y - a.y) +
        Math.hypot(c2.x - c1.x, c2.y - c1.y) +
        Math.hypot(x - c2.x, y - c2.y),
    );
    this.at = { x, y };
    return this;
  }
  // An orthogonal path through the given corners, rounded like the mockup.
  corners(points: Point[], radius = 10) {
    for (let i = 0; i < points.length; i++) {
      const p = points[i];
      const next = points[i + 1];
      if (!next) {
        this.line(p.x, p.y);
        break;
      }
      const prev = this.at;
      const inLen = Math.hypot(p.x - prev.x, p.y - prev.y);
      const outLen = Math.hypot(next.x - p.x, next.y - p.y);
      const k = Math.min(radius, inLen / 2, outLen / 2);
      if (k < 0.5) {
        this.line(p.x, p.y);
        continue;
      }
      const before = {
        x: p.x - ((p.x - prev.x) / inLen) * k,
        y: p.y - ((p.y - prev.y) / inLen) * k,
      };
      const after = {
        x: p.x + ((next.x - p.x) / outLen) * k,
        y: p.y + ((next.y - p.y) / outLen) * k,
      };
      this.line(before.x, before.y);
      this.quad(p.x, p.y, after.x, after.y);
    }
    return this;
  }
  get d() {
    return this.parts.join(" ");
  }
}

export function overlaps(a: Box, b: Box) {
  return (
    a.x < b.x + b.width &&
    b.x < a.x + a.width &&
    a.y < b.y + b.height &&
    b.y < a.y + a.height
  );
}

function r(n: number) {
  return Math.round(n * 10) / 10;
}

// ---------------------------------------------------------------------------
// Layout

interface Unit {
  entries: string[];
  exits: string[];
}

interface LoopInfo {
  id: string;
  name: string;
  max: number;
  entry: string[];
  sources: string[];
  depth: number;
}

interface Link {
  from: string;
  to: string;
  step: string;
  hop?: Hop;
  internal?: "fork" | "join" | "path";
}

const empty: Picture = {
  cards: [],
  edges: [],
  tags: [],
  bounds: { x: 0, y: 0, width: 0, height: 0 },
};

export function present(definition: Definition): Picture {
  const cards = new Map<string, Card>();
  const lanes = new Map<
    string,
    { lane: number; count: number; group: string }
  >();
  const links: Link[] = [];
  const loops: LoopInfo[] = [];
  const card = (
    fields: Partial<Card> &
      Pick<Card, "id" | "step" | "role" | "icon" | "title">,
  ) => {
    const made: Card = {
      subtitle: "",
      loops: [],
      stacked: false,
      approval: false,
      side: false,
      x: 0,
      y: 0,
      width: CARD_WIDTH,
      height: CARD_HEIGHT,
      ...fields,
    };
    cards.set(made.id, made);
    return made;
  };

  const start = card({
    id: ":start",
    step: "",
    role: "start",
    icon: "start",
    title: startName(definition),
    width: START_WIDTH,
    height: START_HEIGHT,
  });

  function unitOf(step: Step, within: string[]): Unit {
    const shared = { step: step.id, loops: within, approval: !!step.approval };
    if (step.loop) {
      const body = layoutContainer(step.loop.steps ?? [], [...within, step.id]);
      const info: LoopInfo = {
        id: step.id,
        name: step.name || step.id,
        max: step.loop.maxIterations ?? 5,
        entry: body.first?.entries ?? [],
        sources: body.returns.get(step.id) ?? [],
        depth: within.length,
      };
      loops.push(info);
      // A pass leaves the Loop from any Step that can end without a match.
      const exits = (step.loop.steps ?? []).flatMap((s) =>
        (s.next ?? []).some((hop) => !hop.when)
          ? []
          : body.units.get(s.id)!.exits,
      );
      return { entries: info.entry, exits };
    }
    if (
      step.review &&
      Array.isArray(step.review.reviewers) &&
      step.review.reviewers.length
    ) {
      const reviewers = step.review.reviewers;
      const titles = reviewerTitles(reviewers);
      const decision = card({
        ...shared,
        id: step.id,
        role: "decision",
        icon: "decision",
        title: step.name || step.id,
        subtitle: subtitleOf(step),
      });
      const entries = reviewers.map((reviewer, i) => {
        const fields = (
          reviewer && typeof reviewer === "object" ? reviewer : {}
        ) as Record<string, unknown>;
        const provider = String(fields.provider ?? "");
        const id = step.id + ":reviewer:" + i;
        card({
          ...shared,
          approval: false,
          id,
          role: "reviewer",
          reviewer: i,
          icon:
            (["codex", "claude", "agy"] as const).find((p) => p === provider) ??
            "agent",
          title: titles[i],
          subtitle: providerName(provider) + " · Read-only",
        });
        links.push({
          from: id,
          to: decision.id,
          step: step.id,
          internal: "join",
        });
        return id;
      });
      return { entries, exits: [decision.id] };
    }
    if (step.parallel) {
      const parallel = step.parallel as {
        collection?: string;
        steps?: Step[];
        branches?: { id: string; steps?: Step[] }[];
      };
      const header = card({
        ...shared,
        id: step.id,
        role: "parallel",
        icon: "parallel",
        title: step.name || step.id,
        subtitle: subtitleOf(step),
      });
      const columns = parallel.collection
        ? [{ id: "item", steps: parallel.steps ?? [] }]
        : (parallel.branches ?? []);
      const exits: string[] = [];
      columns.forEach((column, lane) => {
        let previous = header.id;
        for (const inner of column.steps ?? []) {
          const id = step.id + ":" + column.id + ":" + inner.id;
          card({
            ...shared,
            id,
            role: "path",
            icon: iconOf(inner),
            title: inner.name || inner.id,
            subtitle: subtitleOf(inner),
            stacked: !!parallel.collection,
          });
          if (columns.length > 1)
            lanes.set(id, { lane, count: columns.length, group: step.id });
          links.push({
            from: previous,
            to: id,
            step: step.id,
            internal:
              previous === header.id && columns.length > 1 ? "fork" : "path",
          });
          previous = id;
        }
        if (previous !== header.id) exits.push(previous);
      });
      return {
        entries: [header.id],
        exits: exits.length ? exits : [header.id],
      };
    }
    const made = card({
      ...shared,
      id: step.id,
      role: step.review ? "decision" : "step",
      icon: iconOf(step),
      title: step.name || step.id,
      subtitle: subtitleOf(step),
    });
    return { entries: [made.id], exits: [made.id] };
  }

  function layoutContainer(steps: Step[], within: string[]) {
    const units = new Map<string, Unit>();
    for (const step of steps) units.set(step.id, unitOf(step, within));
    const returns = new Map<string, string[]>();
    for (const step of steps) {
      const unit = units.get(step.id)!;
      const seen = new Set<string>();
      for (const hop of routesOf(step)) {
        if (within.includes(hop.to)) {
          const list = returns.get(hop.to) ?? [];
          for (const exit of unit.exits)
            if (!list.includes(exit)) list.push(exit);
          returns.set(hop.to, list);
          continue;
        }
        const target = units.get(hop.to);
        if (!target || seen.has(hop.to)) continue;
        seen.add(hop.to);
        for (const from of unit.exits)
          for (const to of target.entries)
            links.push({ from, to, step: step.id, hop });
      }
    }
    // Returns to an outer Loop pass through this one.
    for (const [loop, sources] of returns) {
      if (loop === within.at(-1)) continue;
      const outer = pendingReturns.get(loop) ?? [];
      outer.push(...sources);
      pendingReturns.set(loop, outer);
    }
    return {
      units,
      returns,
      first: steps[0] ? units.get(steps[0].id) : undefined,
    };
  }
  const pendingReturns = new Map<string, string[]>();

  const top = layoutContainer(definition.steps ?? [], []);
  for (const info of loops) {
    for (const source of pendingReturns.get(info.id) ?? [])
      if (!info.sources.includes(source)) info.sources.push(source);
  }
  if (top.first)
    for (const to of top.first.entries)
      links.push({ from: start.id, to, step: "" });
  if (cards.size === 1) {
    start.x = -start.width / 2;
    return {
      ...empty,
      cards: [start],
      bounds: { x: start.x, y: 0, width: start.width, height: start.height },
    };
  }

  // Rank by longest path over forward links. Links that close a cycle are
  // drawn on a side lane instead.
  const order = [...cards.keys()];
  const outgoing = new Map<string, Link[]>(order.map((id) => [id, []]));
  for (const link of links) outgoing.get(link.from)?.push(link);
  const back = new Set<Link>();
  const state = new Map<string, 1 | 2>();
  function visit(id: string) {
    state.set(id, 1);
    for (const link of outgoing.get(id) ?? []) {
      const seen = state.get(link.to);
      if (seen === 1) back.add(link);
      else if (!seen) visit(link.to);
    }
    state.set(id, 2);
  }
  visit(start.id);
  for (const id of order) if (!state.has(id)) visit(id);
  const forward = links.filter((l) => !back.has(l));
  const incoming = new Map<string, Link[]>(order.map((id) => [id, []]));
  for (const link of forward) incoming.get(link.to)!.push(link);
  const rank = new Map<string, number>([[start.id, 0]]);
  const pending = new Map(order.map((id) => [id, incoming.get(id)!.length]));
  const queue = order.filter((id) => !pending.get(id));
  for (const id of queue) if (!rank.has(id)) rank.set(id, 1);
  while (queue.length) {
    const id = queue.shift()!;
    for (const link of forward.filter((l) => l.from === id)) {
      rank.set(link.to, Math.max(rank.get(link.to) ?? 0, rank.get(id)! + 1));
      const left = pending.get(link.to)! - 1;
      pending.set(link.to, left);
      if (!left) queue.push(link.to);
    }
  }

  const rows: Card[][] = [];
  for (const id of order) {
    const row = rank.get(id)!;
    (rows[row] ??= []).push(cards.get(id)!);
  }
  for (let i = 0; i < rows.length; i++) rows[i] ??= [];

  // Every card alone in its row shares one width; side-by-side cards share
  // another, so columns stay straight.
  let single = CARD_WIDTH;
  let sibling = SIBLING_WIDTH;
  for (const row of rows.slice(1))
    for (const c of row) {
      const crowded = row.length > 1 || lanes.has(c.id);
      if (crowded) sibling = Math.max(sibling, neededWidth(c));
      else single = Math.max(single, neededWidth(c));
    }
  single = Math.min(MAX_WIDTH, single);
  sibling = Math.min(MAX_WIDTH, sibling);
  start.width = Math.max(START_WIDTH, Math.min(MAX_WIDTH, neededWidth(start)));
  const pitch = sibling + SIBLING_GAP;

  const isFork = (link: Link) =>
    link.internal === "fork" ||
    link.internal === "join" ||
    forward.filter((l) => l.from === link.from).length > 1 ||
    forward.filter((l) => l.to === link.to).length > 1;

  let y = 0;
  rows.forEach((row, index) => {
    if (index > 0) {
      const above = rows[index - 1];
      const crossing = forward.filter(
        (l) => above.some((c) => c.id === l.from) && rank.get(l.to) === index,
      );
      y += index === 1 ? START_GAP : crossing.some(isFork) ? FORK_GAP : ROW_GAP;
      if (index === 1 && crossing.some(isFork)) y += FORK_GAP - ROW_GAP;
    }
    const laned = row.filter((c) => lanes.has(c.id));
    const free = row.filter((c) => !lanes.has(c.id));
    for (const c of row) {
      if (c.role !== "start")
        c.width = row.length > 1 || lanes.has(c.id) ? sibling : single;
      c.y = y;
    }
    for (const c of laned) {
      const { lane, count } = lanes.get(c.id)!;
      c.x = (lane - (count - 1) / 2) * pitch - c.width / 2;
    }
    free.forEach((c, i) => {
      const center =
        (i - (free.length - 1) / 2) * (free.length > 1 ? pitch : 0);
      c.x = center - c.width / 2;
    });
    y += Math.max(...row.map((c) => c.height), 0);
  });

  const all = [...cards.values()];
  const bottom = (c: Card) => c.y + c.height;
  const cx = (c: Card) => c.x + c.width / 2;
  const cy = (c: Card) => c.y + c.height / 2;
  const right = (c: Card) => c.x + c.width;

  // A vertical line at x between two heights, clear of every card?
  const clear = (x: number, from: number, to: number, skip: Card[]) =>
    !all.some(
      (c) =>
        !skip.includes(c) &&
        c.x - 4 < x &&
        x < right(c) + 4 &&
        c.y < to &&
        bottom(c) > from,
    );

  const edges: Edge[] = [];
  const used = new Set<string>();
  let lanesUsed = 0;
  const leftmost = Math.min(...all.map((c) => c.x));

  for (const link of links) {
    const a = cards.get(link.from)!;
    const b = cards.get(link.to)!;
    const key = a.id + ">" + b.id;
    if (used.has(key)) continue;
    used.add(key);
    const conditional = link.hop && isConditional(link.hop);
    const text = conditional ? routeLabel(link.hop!) : "";
    const tone = link.hop && text ? toneOf(link.hop, text) : "plain";
    const kind: Edge["kind"] =
      text && tone === "good" ? "good" : isFork(link) ? "fork" : "plain";
    const x = cx(a);
    const y0 = bottom(a);
    const u = cx(b);
    const v = b.y;
    const path = new Path().move(x, y0);
    // Where a label sits, and on which side of that point.
    let labelAt: Point;
    let leftSide = false;
    const adjacent = !back.has(link) && rank.get(b.id)! === rank.get(a.id)! + 1;
    if (adjacent || (!back.has(link) && x === u && clear(x, y0, v, [a, b]))) {
      const bend = (v - y0) * 0.56;
      if (x === u) {
        path.line(u, v);
        labelAt = { x: x + 12, y: (y0 + v) / 2 };
      } else {
        path.cubic({ x, y: y0 + bend }, { x: u, y: v - bend }, u, v);
        // Beside the upright end of a curve, on its outer side.
        leftSide = u < x;
        labelAt = { x: u + (leftSide ? -8 : 8), y: v - 16 };
      }
    } else {
      // Skip or backward links run on a lane left of every card.
      const lane = leftmost - 24 - lanesUsed++ * 14;
      path.corners([
        { x, y: y0 + 14 },
        { x: lane, y: y0 + 14 },
        { x: lane, y: v - 14 },
        { x: u, y: v - 14 },
        { x: u, y: v },
      ]);
      labelAt = { x: lane - 8, y: (y0 + v) / 2 };
      leftSide = true;
    }
    let label: Label | undefined;
    if (text) {
      const width = Math.ceil(textWidth(text, LABEL_SIZE) + 14);
      const height = 19;
      label = {
        text,
        tone,
        width,
        height,
        x: leftSide ? labelAt.x - width : labelAt.x,
        y: labelAt.y - height / 2,
      };
    }
    edges.push({
      id: key,
      from: a.id,
      to: b.id,
      step: link.step,
      kind,
      path: path.d,
      points: path.points,
      label,
    });
  }

  // Each Loop draws one dashed return path on a rail right of its rows.
  const tags: Tag[] = [];
  const rails = new Map<string, number>();
  const byDepth = [...loops].sort((p, q) => q.depth - p.depth);
  for (const info of byDepth) {
    const entryCards = info.entry.map((id) => cards.get(id)!).filter(Boolean);
    if (!entryCards.length) continue;
    const entry = entryCards.reduce((p, q) => (right(q) > right(p) ? q : p));
    const sources = info.sources.map((id) => cards.get(id)!).filter(Boolean);
    const span = [entry, ...sources];
    const top = Math.min(...span.map((c) => c.y));
    const low = Math.max(...span.map(bottom));
    const members = all.filter(
      (c) => c.loops.includes(info.id) || (c.y >= top && bottom(c) <= low),
    );
    let rail = Math.max(...members.map(right)) + RAIL_GAP;
    for (const inner of loops)
      if (
        inner.depth > info.depth &&
        rails.has(inner.id) &&
        members.some((c) => c.loops.includes(inner.id))
      )
        rail = Math.max(rail, rails.get(inner.id)! + 16);
    rails.set(info.id, rail);
    const text = info.name + " · " + info.max + "×";
    const width = Math.ceil(textWidth(text, TAG_SIZE) + 14 + 16 + 2);
    const height = 22;
    // The tag sits on the rail just below the entry, as in the mockup, or
    // in the next gap that leaves every card, label and line readable.
    const free = (box: Box) =>
      !all.some((c) => overlaps(box, c)) &&
      !tags.some((t) => overlaps(box, t)) &&
      !edges.some(
        (e) =>
          (e.label && overlaps(box, e.label)) ||
          e.points.some(
            (p) =>
              p.x > box.x &&
              p.x < box.x + box.width &&
              p.y > box.y &&
              p.y < box.y + box.height,
          ),
      );
    const center = Math.min(
      Math.max(rail - 25, cx(entry) + 12 + width / 2),
      rail + 14 - width / 2,
    );
    const gaps = [cy(entry) + 43];
    for (const row of rows) {
      const below = Math.min(...row.map((c) => c.y));
      const above = Math.max(
        ...all.filter((c) => bottom(c) <= below).map(bottom),
        -Infinity,
      );
      if (above > bottom(entry) && below <= low) gaps.push((above + below) / 2);
    }
    const tag: Tag = {
      loop: info.id,
      text,
      width,
      height,
      x: rail + 10,
      y: cy(entry) - height / 2,
    };
    for (const middle of gaps) {
      const candidate = {
        ...tag,
        x: center - width / 2,
        y: middle - height / 2,
      };
      if (free(candidate)) {
        Object.assign(tag, candidate);
        break;
      }
    }
    tags.push(tag);
    if (!sources.length) continue;
    entry.side = true;
    const sorted = [...sources].sort((p, q) => cy(q) - cy(p));
    sorted.forEach((source, i) => {
      source.side = true;
      const path = new Path();
      if (source === entry && sources.length === 1) {
        // Only the first card asks for another pass: a small loop on its side.
        path.move(right(source), cy(source) + 9).corners(
          [
            { x: rail, y: cy(source) + 9 },
            { x: rail, y: cy(source) - 9 },
            { x: right(source), y: cy(source) - 9 },
          ],
          9,
        );
      } else if (i === 0) {
        path.move(right(source), cy(source)).corners(
          [
            { x: rail, y: cy(source) },
            { x: rail, y: cy(entry) },
            { x: right(entry), y: cy(entry) },
          ],
          14,
        );
      } else {
        // Later sources join the rail on their way up.
        path.move(right(source), cy(source)).corners(
          [
            { x: rail, y: cy(source) },
            { x: rail, y: cy(source) - 14 },
          ],
          14,
        );
      }
      edges.push({
        id: source.id + ">" + info.id + ":return",
        from: source.id,
        to: entry.id,
        step: source.step,
        kind: "return",
        path: path.d,
        points: path.points,
      });
    });
  }

  const boxes: Box[] = [
    ...all,
    ...tags,
    ...edges.flatMap((e) => (e.label ? [e.label] : [])),
  ];
  const points = edges.flatMap((e) => e.points);
  const left = Math.min(...boxes.map((b) => b.x), ...points.map((p) => p.x));
  const topEdge = Math.min(...boxes.map((b) => b.y), ...points.map((p) => p.y));
  const rightEdge = Math.max(
    ...boxes.map((b) => b.x + b.width),
    ...points.map((p) => p.x),
  );
  const bottomEdge = Math.max(
    ...boxes.map((b) => b.y + b.height),
    ...points.map((p) => p.y),
  );
  return {
    cards: all,
    edges,
    tags,
    bounds: {
      x: left,
      y: topEdge,
      width: rightEdge - left,
      height: bottomEdge - topEdge,
    },
  };
}

// Every Step in the file, with Loop bodies.
export function everyStep(steps: Step[]): Step[] {
  return steps.flatMap((s) => [s, ...everyStep(s.loop?.steps ?? [])]);
}
