// Derive the picture a person reads from a Workflow definition. This module
// is pure: no React, no service calls and no saved positions. The same
// definition always produces the same cards, edges, tags and coordinates.
// Sizes, gaps and curves follow docs/design/workflow-editor.html.
import type { Definition, Route, Step } from "../editor/definition";
import { redact } from "../evidence.ts";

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
  // The text is wider than the card: the full text shows on hover and focus.
  clipped: boolean;
  // A card of a Parallel path: the path and the Step in it.
  branch?: string;
  inner?: string;
}

// Why a Parallel path waits, as its card says in a Run. Path cards are
// laid out wide enough for every reason they may show.
export const waits = {
  milestone: (path: string, milestone: string) =>
    "Waiting for " +
    path +
    " · " +
    milestone.replace(/([a-z0-9])([A-Z])/g, "$1 $2").toLowerCase(),
  capacity: "Waiting for capacity",
  start: "Waiting to start",
  paused: "Waiting · Run paused",
};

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
  // The Loops around the Steps this edge joins: the pass it belongs to.
  loops: string[];
  // A route between Steps names the Step it enters, or for a return the
  // Loop it asks for another pass. Lines inside a Step and from the start
  // pill have none.
  route?: string;
  // A limit edge leaves a Loop's rail for its fallback after the last pass.
  kind: "plain" | "fork" | "good" | "return" | "limit";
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

// Geometry from the mockup, scaled up for readable text.
export const CARD_HEIGHT = 68;
export const START_HEIGHT = 38;
const CARD_WIDTH = 248;
const SIBLING_WIDTH = 192;
const START_WIDTH = 170;
const SIBLING_GAP = 26;
const ROW_GAP = 38;
const FORK_GAP = 51;
const START_GAP = 35;
const RAIL_GAP = 18;
const MAX_WIDTH = 416;

// A Run status mark and the gap before it.
const STATUS_CHROME = 17 + 10;

// Approximate advance widths of Arial and Liberation Sans, the fonts the
// desktop falls back to, in thousandths of an em for ASCII 32 to 126. The
// margin covers WebKitGTK, which sets the same text a few percent wider
// than Firefox. Wide scripts such as CJK take a full em.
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
            : code >= 0x2e80
              ? 1000
              : 700;
  }
  return (units / 1000) * size * 1.15;
}

// The text column of a card: padding, icon, gap and border around it, and
// room for the Run status mark, so Edit and Run draw the same widths. A
// reviewer card tells its state in words, so it keeps no room for a mark.
const CARD_CHROME = 12 * 2 + 31 + 10 + 2;
const chrome = (card: Pick<Card, "approval" | "role">) =>
  CARD_CHROME +
  (card.role === "reviewer" ? 0 : STATUS_CHROME) +
  (card.approval ? APPROVAL_CHROME : 0);
const APPROVAL_CHROME = 22;
// The text sizes in canvas.css, in pixels at 100% zoom. Card heights and
// widths, LABEL_HEIGHT and TAG_HEIGHT follow from them, so change them together.
export const TITLE_SIZE = 15;
export const SUBTITLE_SIZE = 13;
const TAG_SIZE = 13;
const LABEL_SIZE = 13;

export function textSpace(card: Pick<Card, "width" | "approval" | "role">) {
  if (card.role === "start") return card.width - 24 - 16 - 7 - 2;
  return card.width - chrome(card);
}

// A Loop tag: its icon, padding and border around the text.
export function tagWidth(text: string) {
  return Math.ceil(textWidth(text, TAG_SIZE) + 14 + 16 + 2);
}

function neededWidth(card: Card, reserve: string[] = []) {
  const text = Math.max(
    textWidth(card.title, TITLE_SIZE, true),
    ...[card.subtitle, ...reserve].map((t) => textWidth(t, SUBTITLE_SIZE)),
  );
  if (card.role === "start") return Math.ceil(text + 24 + 16 + 7 + 2);
  return Math.ceil(text + chrome(card) + 4);
}

// ---------------------------------------------------------------------------
// Words on the cards

export function words(text: string) {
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

// A strategy or reviewer list given by `{{ … }}` is chosen when the Run
// starts: the card says so instead of showing the braces.
function strategyName(strategy: unknown) {
  return typeof strategy === "string" && strategy && !reference(strategy)
    ? words(strategy)
    : "Review";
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
    const strategy = strategyName(step.review.strategy);
    if (Array.isArray(reviewers))
      return strategy + " · " + plural(reviewers.length, "input");
    if (typeof reviewers === "string" && reference(reviewers))
      return strategy === "Review"
        ? "Reviewers from input"
        : strategy + " · Reviewers from input";
    return strategy;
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
      if (type === "WorkflowRun") {
        const status =
          filter["payload.workflow_run.status"] ??
          filter["payload.action"] ??
          filter["payload.workflow_run.conclusion"];
        if (status === "completed") return "CI finished";
        return typeof status === "string"
          ? "CI " + words(status).toLowerCase()
          : "CI run";
      }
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
  if (when.equals === "" || when.equals === null) return field + " empty";
  if (typeof when.equals === "string") return valueText(when.equals) || field;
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
//
// Every Step is a block: one card, a Review's reviewers over its decision, a
// Parallel header over its paths, or a Loop's body with a rail column on its
// right. A list of Steps (the file or a Loop body) stacks its blocks in
// layers by longest path. Blocks of one layer share it side by side, each
// under the lines that enter it, with room kept for every label. A route
// that skips layers runs in a channel of its own, and a return that cannot
// reach its rail straight across drops to a lane under its layer. Lines are
// drawn last, through the space kept for them.

const LANE_GAP = 10;
const CHANNEL = 6;
const LABEL_HEIGHT = 22;
const TAG_HEIGHT = 28;

interface Block {
  // Extents around the anchor, the x where lines enter the block.
  left: number;
  right: number;
  height: number;
  cards: Card[];
  entries: Card[];
  exits: Card[];
  // A Loop's rail, right of the anchor, and the lowest point a pass joins it.
  rail?: number;
  railBottom?: () => number;
  // The card whose return draws the rail's lowest point.
  railCard?: () => Card;
  // Where a limit line starts when the rail is only the first card's small
  // loop: on that card's side, so it leaves as one clean line.
  railFrom?: () => Point | undefined;
  // Whether a Loop pass can route back, and end without routing back.
  repeats?: boolean;
  place(x: number, y: number): void;
}

interface Flow {
  from: number;
  to: number;
  hops: Hop[];
  // The Loop's limit fallback, drawn from its rail.
  limit: boolean;
  order: number;
  dummies: Item[];
  label?: {
    text: string;
    tone: Label["tone"];
    width: number;
    side: "left" | "right";
    offset: number;
    item: Item;
    rel: number;
  };
}

interface Item {
  unit?: number;
  flow?: Flow;
  layer: number;
  left: number;
  right: number;
  x: number;
}

interface Plan {
  card: Card;
  // The Step that routes back: the card's own, or the Loop or Review
  // around it.
  step: string;
  lane: boolean;
  // Where the line drops to the lane, right of the anchor.
  x: number;
  layer: number;
}

interface List extends Block {
  ax: number;
  ay: number;
  tops: number[];
  heights: number[];
  plans: Plan[];
}

interface Widths {
  single: number;
  sibling: number;
}

const empty: Picture = {
  cards: [],
  edges: [],
  tags: [],
  bounds: { x: 0, y: 0, width: 0, height: 0 },
};

const bottom = (c: Box) => c.y + c.height;
const cx = (c: Box) => c.x + c.width / 2;
const cy = (c: Box) => c.y + c.height / 2;
const right = (c: Box) => c.x + c.width;
const mean = (values: number[]) =>
  values.reduce((sum, v) => sum + v, 0) / Math.max(1, values.length);

// Can a pass of this Loop route back, or end without routing back?
function repeats(loop: Step): boolean {
  return (loop.loop?.steps ?? []).some((s) =>
    routesOf(s).some(
      (hop) =>
        hop.to === loop.id && (!s.loop || !!hop.fallbackKind || exits(s)),
    ),
  );
}
function exits(loop: Step): boolean {
  return (loop.loop?.steps ?? []).some(
    (s) => !(s.next ?? []).some((r) => !r.when) && (!s.loop || exits(s)),
  );
}

// One label for every route a line draws. Routes that together always
// take the line draw it plain.
export function flowLabel(hops: Hop[]): { text: string; tone: Label["tone"] } {
  if (!hops.length || hops.some((hop) => !isConditional(hop)))
    return { text: "", tone: "plain" };
  const texts: string[] = [];
  const failures: string[] = [];
  for (const hop of hops) {
    const named = hop.metadata?.label;
    if (
      hop.fallbackKind &&
      hop.fallbackKind !== "loop" &&
      !(typeof named === "string" && named.trim())
    )
      failures.push(words(hop.fallbackKind).toLowerCase());
    else {
      const text = routeLabel(hop);
      if (!texts.includes(text)) texts.push(text);
    }
  }
  if (failures.length) texts.push("On " + failures.join(" or "));
  const text = redact(texts.join(" or "));
  return {
    text,
    tone:
      hops.length === 1
        ? toneOf(hops[0], text)
        : positive.test(text) && !/ or /.test(text)
          ? "good"
          : "plain",
  };
}

// Find a path around every box, for a line the layout has no space for.
// The layout keeps such lines rare: they come from drafts the service would
// reject.
function detour(from: Point, to: Point, avoid: Box[]): Point[] {
  const step = 8;
  const pad = 6;
  const xs = [from.x, to.x, ...avoid.flatMap((b) => [b.x, right(b)])];
  const ys = [from.y, to.y, ...avoid.flatMap((b) => [b.y, bottom(b)])];
  const x0 = Math.min(...xs) - 64;
  const y0 = Math.min(...ys) - 64;
  const w = Math.ceil((Math.max(...xs) + 64 - x0) / step) + 1;
  const h = Math.ceil((Math.max(...ys) + 64 - y0) / step) + 1;
  const blocked = new Uint8Array(w * h);
  for (const b of avoid)
    for (let gx = 0; gx < w; gx++) {
      const x = x0 + gx * step;
      if (x < b.x - pad || x > right(b) + pad) continue;
      for (let gy = 0; gy < h; gy++) {
        const y = y0 + gy * step;
        if (y >= b.y - pad && y <= bottom(b) + pad) blocked[gy * w + gx] = 1;
      }
    }
  const cell = (p: Point) => [
    Math.round((p.x - x0) / step),
    Math.round((p.y - y0) / step),
  ];
  const [sx, sy] = cell(from);
  const [tx, ty] = cell(to);
  blocked[sy * w + sx] = 0;
  blocked[ty * w + tx] = 0;
  const moves = [
    [0, 1],
    [1, 0],
    [0, -1],
    [-1, 0],
  ];
  // States are cell * 4 + direction, so a turn can cost extra.
  const cost = new Float64Array(w * h * 4).fill(Infinity);
  const parent = new Int32Array(w * h * 4).fill(-1);
  const heap: [number, number][] = [];
  const push = (f: number, s: number) => {
    heap.push([f, s]);
    let i = heap.length - 1;
    while (i > 0) {
      const p = (i - 1) >> 1;
      if (heap[p][0] <= heap[i][0]) break;
      [heap[p], heap[i]] = [heap[i], heap[p]];
      i = p;
    }
  };
  const pop = () => {
    const top = heap[0];
    const last = heap.pop()!;
    if (heap.length) {
      heap[0] = last;
      let i = 0;
      for (;;) {
        const l = 2 * i + 1;
        const r = l + 1;
        let m = i;
        if (l < heap.length && heap[l][0] < heap[m][0]) m = l;
        if (r < heap.length && heap[r][0] < heap[m][0]) m = r;
        if (m === i) break;
        [heap[m], heap[i]] = [heap[i], heap[m]];
        i = m;
      }
    }
    return top;
  };
  const start = (sy * w + sx) * 4;
  cost[start] = 0;
  push(Math.abs(tx - sx) + Math.abs(ty - sy), start);
  let goal = -1;
  while (heap.length) {
    const [, state] = pop();
    const at = state >> 2;
    const dir = state & 3;
    const gx = at % w;
    const gy = (at - gx) / w;
    if (gx === tx && gy === ty) {
      goal = state;
      break;
    }
    moves.forEach(([dx, dy], d) => {
      const nx = gx + dx;
      const ny = gy + dy;
      if (nx < 0 || ny < 0 || nx >= w || ny >= h || blocked[ny * w + nx])
        return;
      const next = (ny * w + nx) * 4 + d;
      const c = cost[state] + 1 + (d !== dir && state !== start ? 3 : 0);
      if (c >= cost[next]) return;
      cost[next] = c;
      parent[next] = state;
      push(c + Math.abs(tx - nx) + Math.abs(ty - ny), next);
    });
  }
  if (goal < 0) return [to];
  const cells: Point[] = [];
  for (let s = goal; s >= 0; s = parent[s]) {
    const at = s >> 2;
    const gx = at % w;
    cells.unshift({ x: x0 + gx * step, y: y0 + ((at - gx) / w) * step });
  }
  // Keep the corners only.
  const corners = cells.filter((p, i) => {
    const a = cells[i - 1];
    const b = cells[i + 1];
    return (
      !a ||
      !b ||
      !((a.x === p.x && p.x === b.x) || (a.y === p.y && p.y === b.y))
    );
  });
  return [...corners, to];
}

export function present(definition: Definition): Picture {
  // The first pass finds the widest text alone in a row and side by side,
  // so columns stay straight. A Loop whose tag finds no gap on its rail is
  // given room beside its first card.
  const first = build(
    definition,
    { single: CARD_WIDTH, sibling: SIBLING_WIDTH },
    new Set(),
  );
  const widths = {
    single: Math.min(MAX_WIDTH, first.single),
    sibling: Math.min(MAX_WIDTH, first.sibling),
  };
  const wide = new Set<string>();
  for (;;) {
    const result = build(definition, widths, wide);
    const more = result.cramped.filter((id) => !wide.has(id));
    if (!more.length) return result.picture;
    more.forEach((id) => wide.add(id));
  }
}

function build(definition: Definition, widths: Widths, wide: Set<string>) {
  const cards: Card[] = [];
  let single = CARD_WIDTH;
  let sibling = SIBLING_WIDTH;
  const pitch = widths.sibling + SIBLING_GAP;
  const needs = new Map<Card, number>();
  const make = (
    fields: Partial<Card> &
      Pick<Card, "id" | "step" | "role" | "icon" | "title">,
    crowded: boolean,
    // Text a Run may show in place of the subtitle.
    reserve: string[] = [],
    // A card of one of several Parallel paths: its path sets its width.
    path = false,
  ) => {
    const made: Card = {
      subtitle: "",
      loops: [],
      stacked: false,
      approval: false,
      side: false,
      clipped: false,
      x: 0,
      y: 0,
      width: crowded ? widths.sibling : widths.single,
      height: CARD_HEIGHT,
      ...fields,
    };
    // No card shows a credential, in the editor or a Run.
    made.title = redact(made.title);
    made.subtitle = redact(made.subtitle);
    const need = neededWidth(made, reserve.map(redact));
    if (path) needs.set(made, need);
    else if (crowded) sibling = Math.max(sibling, need);
    else single = Math.max(single, need);
    made.clipped = need > made.width;
    cards.push(made);
    return made;
  };

  // Lines between cards, drawn once every card has its place.
  const internal: {
    from: Card;
    to: Card;
    step: string;
    loops: string[];
    fork: boolean;
  }[] = [];
  const lines: (() => void)[] = [];
  const returns: (() => void)[] = [];
  const tagged: (() => void)[] = [];
  const edges: Edge[] = [];
  const forks = new Set<Edge>();
  const tags: Tag[] = [];
  const cramped: string[] = [];

  function leaf(c: Card): Block {
    return {
      left: -c.width / 2,
      right: c.width / 2,
      height: c.height,
      cards: [c],
      entries: [c],
      exits: [c],
      place(x, y) {
        c.x = x - c.width / 2;
        c.y = y;
      },
    };
  }

  // Cards side by side, centered on the anchor.
  const offset = (i: number, n: number) =>
    n > 1 ? (i - (n - 1) / 2) * pitch : 0;

  function unit(step: Step, within: string[], crowded: boolean): Block {
    const shared = { step: step.id, loops: within, approval: !!step.approval };
    if (step.loop) return loop(step, within, crowded);
    const reviewers = step.review?.reviewers;
    if (Array.isArray(reviewers) && reviewers.length) {
      const n = reviewers.length;
      const titles = reviewerTitles(reviewers);
      // The third reviewer of an adjudicated Review decides.
      const judge =
        /adjudicated/i.test(step.review!.strategy) && n === 3 ? 2 : -1;
      const row = reviewers.map((reviewer, i) => {
        const fields = (
          reviewer && typeof reviewer === "object" ? reviewer : {}
        ) as Record<string, unknown>;
        const provider = String(fields.provider ?? "");
        return make(
          {
            ...shared,
            approval: false,
            id: step.id + ":reviewer:" + i,
            role: "reviewer",
            reviewer: i,
            icon:
              (["codex", "claude", "agy"] as const).find(
                (p) => p === provider,
              ) ?? "agent",
            title: titles[i],
            subtitle:
              providerName(provider) +
              (i === judge ? " · Adjudicator" : " · Read-only"),
          },
          crowded || n > 1,
        );
      });
      const decision = make(
        {
          ...shared,
          id: step.id,
          role: "decision",
          icon: "decision",
          title: step.name || step.id,
          subtitle: subtitleOf(step),
        },
        crowded,
      );
      const gap = n > 1 ? FORK_GAP : ROW_GAP;
      for (const c of row)
        internal.push({
          from: c,
          to: decision,
          step: step.id,
          loops: within,
          fork: n > 1,
        });
      return {
        left: Math.min(-decision.width / 2, offset(0, n) - row[0].width / 2),
        right: Math.max(
          decision.width / 2,
          offset(n - 1, n) + row[0].width / 2,
        ),
        height: CARD_HEIGHT * 2 + gap,
        cards: [...row, decision],
        entries: row,
        exits: [decision],
        place(x, y) {
          row.forEach((c, i) => {
            c.x = x + offset(i, n) - c.width / 2;
            c.y = y;
          });
          decision.x = x - decision.width / 2;
          decision.y = y + CARD_HEIGHT + gap;
        },
      };
    }
    if (step.parallel) {
      const parallel = step.parallel as {
        collection?: string;
        concurrency?: number;
        steps?: Step[];
        branches?: {
          id: string;
          steps?: Step[];
          dependsOn?: { branchId: string; milestone: string }[];
        }[];
      };
      const header = make(
        {
          ...shared,
          id: step.id,
          role: "parallel",
          icon: "parallel",
          title: step.name || step.id,
          subtitle: subtitleOf(step),
        },
        crowded,
      );
      const columns = parallel.collection
        ? [{ id: "item", steps: parallel.steps ?? [] }]
        : (parallel.branches ?? []);
      const n = columns.length;
      // A path's next Step may wait for a slot or for the Run to resume;
      // its first may wait for another path's milestone.
      const reasons = [
        parallel.concurrency ? waits.capacity : waits.start,
        waits.paused,
      ];
      const lanes = columns.map((column) =>
        (column.steps ?? []).map((inner, j) => {
          const name = inner.name || inner.id;
          const after =
            !j && "dependsOn" in column && Array.isArray(column.dependsOn)
              ? column.dependsOn.map((d) =>
                  waits.milestone(d.branchId, d.milestone),
                )
              : [];
          return make(
            {
              ...shared,
              id: step.id + ":" + column.id + ":" + inner.id,
              role: "path",
              icon: iconOf(inner),
              // Side by side, each path's first card names its path.
              title:
                !j && n > 1 && !parallel.collection
                  ? column.id + " · " + name
                  : name,
              subtitle: subtitleOf(inner),
              stacked: !!parallel.collection,
              branch: column.id,
              inner: inner.id,
              approval: !!inner.approval,
            },
            crowded || n > 1,
            parallel.collection ? [] : [...reasons, ...after],
            n > 1,
          );
        }),
      );
      // Side by side, each path is as wide as its widest card, so one long
      // reason does not widen every path.
      const laneWidths = lanes.map((lane) =>
        Math.min(
          MAX_WIDTH,
          Math.max(widths.sibling, ...lane.map((c) => needs.get(c) ?? 0)),
        ),
      );
      if (n > 1)
        lanes.forEach((lane, k) =>
          lane.forEach((c) => {
            c.width = laneWidths[k];
            c.clipped = (needs.get(c) ?? 0) > c.width;
          }),
        );
      const total =
        laneWidths.reduce((sum, w) => sum + w, 0) + SIBLING_GAP * (n - 1);
      const centers = laneWidths.map(
        (w, k) =>
          -total / 2 +
          laneWidths.slice(0, k).reduce((sum, v) => sum + v, 0) +
          SIBLING_GAP * k +
          w / 2,
      );
      const at = (k: number) => (n > 1 ? centers[k] : offset(k, n));
      const gap = n > 1 ? FORK_GAP : ROW_GAP;
      const exits: Card[] = [];
      let left = -header.width / 2;
      let rightmost = header.width / 2;
      lanes.forEach((lane, k) => {
        lane.forEach((c, j) => {
          internal.push({
            from: j ? lane[j - 1] : header,
            to: c,
            step: step.id,
            loops: within,
            fork: !j && n > 1,
          });
          left = Math.min(left, at(k) - c.width / 2);
          rightmost = Math.max(rightmost, at(k) + c.width / 2);
        });
        if (lane.length) exits.push(lane.at(-1)!);
      });
      const tallest = Math.max(0, ...lanes.map((lane) => lane.length));
      return {
        left,
        right: rightmost,
        height: tallest
          ? CARD_HEIGHT + gap + tallest * CARD_HEIGHT + (tallest - 1) * ROW_GAP
          : CARD_HEIGHT,
        cards: [header, ...lanes.flat()],
        entries: [header],
        exits: exits.length ? exits : [header],
        place(x, y) {
          header.x = x - header.width / 2;
          header.y = y;
          lanes.forEach((lane, k) =>
            lane.forEach((c, j) => {
              c.x = x + at(k) - c.width / 2;
              c.y = y + CARD_HEIGHT + gap + j * (CARD_HEIGHT + ROW_GAP);
            }),
          );
        },
      };
    }
    return leaf(
      make(
        {
          ...shared,
          id: step.id,
          role: step.review ? "decision" : "step",
          icon: iconOf(step),
          title: step.name || step.id,
          subtitle: subtitleOf(step),
        },
        crowded,
      ),
    );
  }

  function loop(step: Step, within: string[], crowded: boolean): Block {
    const body = list(step.loop!.steps ?? [], [...within, step.id], crowded);
    const text = redact(
      (step.name || step.id) + " · " + (step.loop!.maxIterations ?? 5) + "×",
    );
    const width = tagWidth(text);
    const rail = body.right + RAIL_GAP;
    const entry = () =>
      body.entries.reduce((p, q) => (right(q) > right(p) ? q : p));
    const absRail = () => body.ax + rail;
    // Where each return joins the rail or its lane.
    const joins = () =>
      body.plans.map((plan) => {
        const s = plan.card;
        const laneY =
          body.ay + body.tops[plan.layer] + body.heights[plan.layer] + LANE_GAP;
        return { plan, y: plan.lane ? laneY : cy(s), drop: body.ax + plan.x };
      });
    const selfLoop = () =>
      body.plans.length === 1 &&
      !body.plans[0].lane &&
      body.plans[0].card === entry();
    const lowest = () =>
      [...joins()].sort((p, q) => q.y - p.y || p.drop - q.drop)[0];
    const railBottom = () => (selfLoop() ? cy(entry()) + 9 : lowest().y);
    returns.push(() => {
      if (!body.entries.length || !body.plans.length) return;
      const top = entry();
      const x = absRail();
      top.side = true;
      const add = (s: Card, from: string, path: Path) => {
        s.side = true;
        edges.push({
          id: s.id + ">" + step.id + ":return",
          from: s.id,
          to: top.id,
          step: from,
          loops: [...within, step.id],
          route: step.id,
          kind: "return",
          path: path.d,
          points: path.points,
        });
      };
      if (selfLoop()) {
        // Only the first card asks for another pass: a small loop on its side.
        add(
          top,
          body.plans[0].step,
          new Path().move(right(top), cy(top) + 9).corners(
            [
              { x, y: cy(top) + 9 },
              { x, y: cy(top) - 9 },
              { x: right(top), y: cy(top) - 9 },
            ],
            9,
          ),
        );
        return;
      }
      const all = joins();
      const bottomJoin = all.find((j) => j.plan === lowest().plan)!;
      for (const join of all) {
        const s = join.plan.card;
        const path = new Path().move(right(s), cy(s));
        if (join.plan.lane && Number.isNaN(join.drop)) {
          const avoid = cards.filter((c) => c !== s);
          path.corners(
            detour({ x: right(s) + 8, y: cy(s) }, { x, y: join.y }, avoid),
            8,
          );
          path.corners([{ x, y: join.y - 14 }]);
          add(s, join.plan.step, path);
          continue;
        }
        const route: Point[] = join.plan.lane
          ? [
              { x: join.drop, y: cy(s) },
              { x: join.drop, y: join.y },
            ]
          : [];
        if (join === bottomJoin)
          route.push(
            { x, y: join.y },
            { x, y: cy(top) },
            { x: right(top), y: cy(top) },
          );
        else if (
          join.plan.lane &&
          all.some(
            (other) =>
              other.plan.lane && other.y === join.y && other.drop < join.drop,
          )
        )
          // Another return draws this lane: join it.
          route.push({ x: join.drop + 14, y: join.y });
        else route.push({ x, y: join.y }, { x, y: join.y - 14 });
        add(s, join.plan.step, path.corners(route, join.plan.lane ? 10 : 14));
      }
    });
    tagged.push(() => {
      if (!body.entries.length) return;
      const top = entry();
      const x = absRail();
      const own = (e: Edge) =>
        (e.kind === "return" && e.id.endsWith(">" + step.id + ":return")) ||
        (e.kind === "limit" && e.step === step.id);
      // A tag may sit on its own rail, never on another line.
      const free = (box: Box) =>
        !cards.some((c) => overlaps(box, c)) &&
        !tags.some((t) => overlaps(box, t)) &&
        !edges.some(
          (e) =>
            (e.label && overlaps(box, e.label)) ||
            e.points.some(
              (p) =>
                !(own(e) && Math.abs(p.x - x) < 1) &&
                p.x > box.x &&
                p.x < box.x + box.width &&
                p.y > box.y &&
                p.y < box.y + box.height,
            ),
        );
      const center = Math.min(
        Math.max(x - 25, cx(top) + 12 + width / 2),
        x + 14 - width / 2,
      );
      // On the rail just below the first card, as in the mockup, or in the
      // next gap of the body.
      const ys = [cy(top) + CARD_HEIGHT / 2 + TAG_HEIGHT / 2 + 1];
      for (let l = 0; l + 1 < body.tops.length; l++)
        ys.push(
          body.ay + (body.tops[l] + body.heights[l] + body.tops[l + 1]) / 2,
        );
      const candidates: Box[] = ys.map((y) => ({
        x: center - width / 2,
        y: y - TAG_HEIGHT / 2,
        width,
        height: TAG_HEIGHT,
      }));
      // Beside the first card, right of the rail, in room kept for it.
      const beside = [0, -15, 15].map((dy) => ({
        x: x + 10,
        y: cy(top) + dy - TAG_HEIGHT / 2,
        width,
        height: TAG_HEIGHT,
      }));
      let box = candidates.find(free);
      if (!box) {
        if (!wide.has(step.id)) cramped.push(step.id);
        box = beside.find(free) ?? beside[0];
      }
      tags.push({ loop: step.id, text, ...box });
    });
    return {
      left: body.left,
      right: wide.has(step.id) ? rail + 10 + width + 6 : rail + 14,
      height: body.height,
      cards: body.cards,
      entries: body.entries,
      exits: body.exits,
      rail,
      railBottom,
      railCard: () => (selfLoop() ? entry() : lowest().plan.card),
      railFrom: () =>
        selfLoop() ? { x: right(entry()), y: cy(entry()) + 9 } : undefined,
      repeats: body.plans.length > 0,
      place: (x, y) => body.place(x, y),
    };
  }

  function list(steps: Step[], within: string[], crowded: boolean): List {
    const loopId = within.at(-1);
    const n = steps.length;
    const index = new Map(steps.map((s, i) => [s.id, i]));

    // Routes between the Steps of this list, one flow per pair.
    const flows: Flow[] = [];
    const back: number[] = [];
    steps.forEach((s, i) => {
      const again = s.loop ? repeats(s) : false;
      const out = s.loop ? exits(s) : true;
      routesOf(s).forEach((hop, order) => {
        if (loopId !== undefined && hop.to === loopId) {
          if ((out || hop.fallbackKind) && !back.includes(i)) back.push(i);
          return;
        }
        const j = index.get(hop.to);
        if (j === undefined || j === i) return;
        const limit = hop.fallbackKind === "loop";
        // A fallback no pass can reach, or an exit no pass can take, is
        // never followed.
        if (limit ? !again : !out) return;
        let flow = flows.find(
          (f) => f.from === i && f.to === j && f.limit === limit,
        );
        if (!flow) {
          flow = { from: i, to: j, hops: [], limit, order, dummies: [] };
          flows.push(flow);
        }
        flow.hops.push(hop);
      });
    });

    // Longest-path layers. A draft may hold a cycle: its closing route
    // takes no part in layering and is drawn around the cards.
    const state: number[] = new Array(n).fill(0);
    const cyclic = new Set<Flow>();
    const visit = (i: number) => {
      state[i] = 1;
      for (const f of flows)
        if (f.from === i) {
          if (state[f.to] === 1) cyclic.add(f);
          else if (!state[f.to]) visit(f.to);
        }
      state[i] = 2;
    };
    for (let i = 0; i < n; i++) if (!state[i]) visit(i);
    const forward = flows.filter((f) => !cyclic.has(f));
    const rank: number[] = new Array(n).fill(0);
    const waiting = steps.map(
      (_, i) => forward.filter((f) => f.to === i).length,
    );
    const queue = steps.map((_, i) => i).filter((i) => !waiting[i]);
    while (queue.length) {
      const i = queue.shift()!;
      for (const f of forward)
        if (f.from === i) {
          rank[f.to] = Math.max(rank[f.to], rank[i] + 1);
          if (!--waiting[f.to]) queue.push(f.to);
        }
    }
    const layers: Item[][] = [];
    for (let i = 0; i < n; i++)
      (layers[rank[i]] ??= []).push({
        unit: i,
        layer: rank[i],
        left: 0,
        right: 0,
        x: 0,
      });
    for (let l = 0; l < layers.length; l++) layers[l] ??= [];
    for (const f of forward)
      for (let l = rank[f.from] + 1; l < rank[f.to]; l++) {
        const item: Item = {
          flow: f,
          layer: l,
          left: -CHANNEL,
          right: CHANNEL,
          x: 0,
        };
        layers[l].push(item);
        f.dummies.push(item);
      }
    const itemOf = new Map<number, Item>();
    for (const layer of layers)
      for (const item of layer)
        if (item.unit !== undefined) itemOf.set(item.unit, item);

    // Blocks: a card that shares its layer is side by side with another.
    const shared = layers.map(
      (layer) => layer.filter((it) => it.unit !== undefined).length > 1,
    );
    const blocks = steps.map((s, i) =>
      unit(s, within, crowded || shared[rank[i]]),
    );
    for (const [i, item] of itemOf) {
      item.left = blocks[i].left;
      item.right = blocks[i].right;
    }

    // Where a flow leaves its source, right of the anchor.
    const ports = (f: Flow) =>
      f.limit
        ? [itemOf.get(f.from)!.x + blocks[f.from].rail!]
        : blocks[f.from].exits.map(cx);
    const ends = (item: Item) =>
      item.unit !== undefined ? blocks[item.unit].entries.map(cx) : [item.x];
    const incoming = (item: Item) =>
      item.flow
        ? [
            item.flow.dummies[item.flow.dummies.indexOf(item) - 1]?.x ??
              mean(ports(item.flow)),
          ]
        : forward
            .filter((f) => f.to === item.unit)
            .flatMap((f) =>
              f.dummies.length ? [f.dummies.at(-1)!.x] : ports(f),
            );
    // A channel or a limit fallback pulls less than a Step's own line, so
    // the main column stays straight.
    const upright = new Set<Item>();
    const weight = (item: Item) =>
      upright.has(item)
        ? 1e6
        : item.flow || forward.every((f) => f.to !== item.unit || f.limit)
          ? 0.3
          : 1;
    const pack = (layer: Item[], desire: number[]) => {
      // Each item as near its desired x as the gaps allow: merge clusters
      // that would overlap and center each on its members' wishes.
      const offs: number[] = [];
      const clusters: {
        first: number;
        last: number;
        sum: number;
        count: number;
      }[] = [];
      layer.forEach((item, i) => {
        offs[i] = 0;
        const w = l0(item) ? 1 : weight(item);
        clusters.push({ first: i, last: i, sum: desire[i] * w, count: w });
        while (clusters.length > 1) {
          const p = clusters[clusters.length - 2];
          const q = clusters[clusters.length - 1];
          const end = p.sum / p.count + offs[p.last] + layer[p.last].right;
          const start = q.sum / q.count + layer[q.first].left;
          if (start - end >= SIBLING_GAP - 0.01) break;
          const shift =
            offs[p.last] +
            layer[p.last].right +
            SIBLING_GAP -
            layer[q.first].left;
          for (let k = q.first; k <= q.last; k++) offs[k] += shift;
          // Every member of q now sits shift further from p's first.
          p.sum += q.sum - shift * q.count;
          p.count += q.count;
          p.last = q.last;
          clusters.pop();
        }
      });
      for (const c of clusters)
        for (let k = c.first; k <= c.last; k++)
          layer[k].x = c.sum / c.count + offs[k];
    };
    const l0 = (item: Item) => item.layer === 0;
    const placeLayer = (layer: Item[]) => {
      for (const item of layer)
        if (item.unit !== undefined) blocks[item.unit].place(item.x, 0);
    };

    layers.forEach((layer, l) => {
      if (l === 0) {
        // The first Step anchors the list. Steps nothing reaches sit left.
        layer.sort((p, q) =>
          p.unit === 0 ? 1 : q.unit === 0 ? -1 : p.unit! - q.unit!,
        );
        pack(
          layer,
          layer.map(() => 0),
        );
        const anchor = layer.find((it) => it.unit === 0)?.x ?? 0;
        for (const item of layer) item.x -= anchor;
        placeLayer(layer);
        return;
      }
      const wish = new Map(layer.map((item) => [item, mean(incoming(item))]));
      // Equal wishes keep route order; a Step that asks for another pass
      // goes right, toward the rail.
      const key = (item: Item) => {
        const f = item.flow ?? forward.find((g) => g.to === item.unit);
        return [
          wish.get(item)!,
          loopId !== undefined &&
          item.unit !== undefined &&
          back.includes(item.unit)
            ? 1
            : 0,
          f?.order ?? 0,
          f ? (item.flow ? f.to + 0.5 : f.to) : (item.unit ?? 0),
        ];
      };
      const keys = new Map(layer.map((item) => [item, key(item)]));
      layer.sort((p, q) => {
        const a = keys.get(p)!;
        const b = keys.get(q)!;
        for (let k = 0; k < a.length; k++)
          if (a[k] !== b[k]) return a[k] - b[k];
        return 0;
      });
      const desire = layer.map((item) => wish.get(item)!);
      pack(layer, desire);
      placeLayer(layer);
      // Keep room for each label beside the end of its line, on the
      // outer side of its curve. Moving a card can change that side, so
      // repeat until the sides settle.
      const extents = new Map(layer.map((it) => [it, [it.left, it.right]]));
      for (let round = 0; round < 3; round++) {
        const used = new Set<string>();
        let changed = false;
        for (const it of layer) [it.left, it.right] = extents.get(it)!;
        for (const f of forward) {
          const item = f.dummies[0] ?? itemOf.get(f.to)!;
          if (item.layer !== l) continue;
          const { text, tone } = flowLabel(f.hops);
          if (!text) continue;
          const source = mean(ports(f));
          const xs = ends(item);
          const lo = Math.min(...xs);
          const hi = Math.max(...xs);
          let side: "left" | "right" = lo < source - 0.5 ? "left" : "right";
          let end = side === "left" ? lo : hi;
          let straight = Math.abs(end - source) < 0.5;
          if (used.has(end + side)) {
            side = side === "left" ? "right" : "left";
            end = side === "left" ? lo : hi;
            straight = false;
          }
          used.add(end + side);
          const width = Math.ceil(textWidth(text, LABEL_SIZE) + 14);
          const gap = straight ? 12 : 8;
          const rel = end - item.x;
          if (f.label?.side !== side) changed = true;
          // A labelled line that runs straight down stays straight.
          if (straight && !round) upright.add(item);
          f.label = { text, tone, width, side, offset: gap, item, rel };
          if (side === "left")
            item.left = Math.min(item.left, rel - gap - width - 4);
          else item.right = Math.max(item.right, rel + gap + width + 4);
        }
        if (!changed) break;
        pack(layer, desire);
        placeLayer(layer);
      }
    });

    const items = layers.flat();
    const left = Math.min(0, ...items.map((it) => it.x + it.left));
    const rightEdge = Math.max(0, ...items.map((it) => it.x + it.right));
    const rail = rightEdge + RAIL_GAP;

    // Returns: straight across to the rail when nothing is in the way,
    // otherwise down beside the card to a lane under its layer.
    const heights = layers.map((layer) =>
      Math.max(
        0,
        ...layer.map((it) =>
          it.unit !== undefined ? blocks[it.unit].height : 0,
        ),
      ),
    );
    const plans: Plan[] = [];
    const lane = layers.map(() => false);
    for (const i of loopId !== undefined ? back : []) {
      const l = rank[i];
      placeLayer(layers[l]);
      const near = layers[l].flatMap((it) =>
        it.unit !== undefined ? blocks[it.unit].cards : [],
      );
      for (const s of blocks[i].exits) {
        const y = cy(s);
        const blocked = (x0: number, x1: number, y0: number, y1: number) =>
          near.some(
            (c) =>
              c !== s &&
              c.x - 4 < x1 &&
              right(c) + 4 > x0 &&
              c.y - 4 < y1 &&
              bottom(c) + 4 > y0,
          );
        if (!blocked(right(s), rail, y - 2, y + 2)) {
          plans.push({
            card: s,
            step: steps[i].id,
            lane: false,
            x: rail,
            layer: l,
          });
          continue;
        }
        const drop = right(s) + SIBLING_GAP / 2;
        const clear =
          !blocked(right(s), drop, y - 2, y + 2) &&
          !blocked(drop, drop, y, heights[l] + LANE_GAP);
        plans.push({
          card: s,
          step: steps[i].id,
          lane: true,
          x: clear ? drop : NaN,
          layer: l,
        });
        lane[l] = true;
      }
    }

    // Heights: a gap where lines bend is taller, and a lane adds its own.
    const tops: number[] = [];
    layers.forEach((layer, l) => {
      if (!l) return tops.push(0);
      const segments: { flow: Flow; from: number; to: number }[] = [];
      for (const f of forward) {
        if (!(rank[f.from] < l && l <= rank[f.to])) continue;
        const before =
          rank[f.from] === l - 1
            ? ports(f)
            : [f.dummies[l - 1 - rank[f.from] - 1].x];
        const after =
          rank[f.to] === l
            ? ends(itemOf.get(f.to)!)
            : [f.dummies[l - rank[f.from] - 1].x];
        for (const from of before)
          for (const to of after) segments.push({ flow: f, from, to });
      }
      const bends = segments.some((g) => Math.abs(g.from - g.to) > 0.5);
      // Lines cross the middle of a gap and run nearly upright near its
      // end, where labels sit. Lengthen the gap until no other line
      // crosses a label.
      const labelled = forward.flatMap((f) =>
        f.label && f.label.item.layer === l ? [f] : [],
      );
      const crosses = (gap: number) =>
        labelled.some((f) => {
          const label = f.label!;
          const end = label.item.x + label.rel;
          const x0 =
            label.side === "left"
              ? end - label.offset - label.width
              : end + label.offset;
          const top = gap - 16 - LABEL_HEIGHT / 2;
          return segments.some((g) => {
            if (g.flow === f) return false;
            const b = gap * 0.56;
            for (let k = 0; k <= 32; k++) {
              const t = k / 32;
              const x = g.from + (g.to - g.from) * (3 * t * t - 2 * t * t * t);
              const y =
                3 * b * t * (1 - t) ** 2 +
                3 * (gap - b) * t * t * (1 - t) +
                gap * t ** 3;
              if (
                x > x0 - 3 &&
                x < x0 + label.width + 3 &&
                y > top - 3 &&
                y < top + LABEL_HEIGHT + 3
              )
                return true;
            }
            return false;
          });
        });
      let gap = bends ? FORK_GAP : ROW_GAP;
      while (crosses(gap) && gap < FORK_GAP + 96) gap += 8;
      tops.push(
        tops[l - 1] + heights[l - 1] + gap + (lane[l - 1] ? LANE_GAP : 0),
      );
    });
    const last = layers.length - 1;
    const height = n
      ? tops[last] + heights[last] + (lane[last] ? LANE_GAP + 6 : 0)
      : 0;

    const self: List = {
      left,
      right: rightEdge,
      height,
      cards: blocks.flatMap((b) => b.cards),
      entries: n ? blocks[0].entries : [],
      exits: steps.flatMap((s, i) =>
        (s.next ?? []).some((r) => !r.when) ? [] : blocks[i].exits,
      ),
      ax: 0,
      ay: 0,
      tops,
      heights,
      plans,
      place(x, y) {
        self.ax = x;
        self.ay = y;
        for (const [i, item] of itemOf)
          blocks[i].place(x + item.x, y + tops[item.layer]);
      },
    };

    lines.push(() => {
      const { ax, ay } = self;
      const top = (l: number) => ay + tops[l];
      const floor = (l: number) => ay + tops[l] + heights[l];
      for (const f of flows) {
        const sources: { at: Point; card?: Card; from?: Point }[] = f.limit
          ? [
              {
                at: {
                  x: ax + itemOf.get(f.from)!.x + blocks[f.from].rail!,
                  y: blocks[f.from].railBottom!(),
                },
                from: blocks[f.from].railFrom!(),
              },
            ]
          : blocks[f.from].exits.map((c) => ({
              at: { x: cx(c), y: bottom(c) },
              card: c,
            }));
        const label = f.label;
        let labelled = false;
        for (const source of sources)
          for (const target of blocks[f.to].entries) {
            const { card, from } = source;
            let at = source.at;
            const path = new Path();
            if (from) {
              // Along the small loop's first line, so the dashes match.
              at = { x: at.x, y: from.y + 9 };
              path
                .move(from.x, from.y)
                .corners([{ x: at.x, y: from.y }, at], 9);
            } else path.move(at.x, at.y);
            const { text, tone } = flowLabel(f.hops);
            let ok = !cyclic.has(f);
            let point = { ...at };
            const below = floor(rank[f.from]);
            if (ok && point.y < below - 0.5) {
              ok = !cards.some(
                (c) =>
                  c !== card &&
                  c.x - 4 < point.x &&
                  point.x < right(c) + 4 &&
                  c.y < below &&
                  bottom(c) > point.y,
              );
              point = { x: point.x, y: below };
            }
            if (ok) {
              if (point.y > at.y) path.line(point.x, point.y);
              for (const d of f.dummies) {
                const x = ax + d.x;
                bend(path, point, x, top(d.layer));
                path.line(x, floor(d.layer));
                point = { x, y: floor(d.layer) };
              }
              bend(path, point, cx(target), target.y);
            } else {
              path.line(at.x, at.y + 12);
              path.corners(
                detour(
                  { x: at.x, y: at.y + 12 },
                  { x: cx(target), y: target.y - 12 },
                  cards.filter((c) => c !== card || !cyclic.has(f)),
                ),
                8,
              );
              path.line(cx(target), target.y);
            }
            let box: Label | undefined;
            if (label && !labelled) {
              const end = ax + label.item.x + label.rel;
              const passes = f.dummies.length
                ? true
                : Math.abs(cx(target) - end) < 0.5;
              if (passes) {
                labelled = true;
                const y = top(label.item.layer) - 16 - LABEL_HEIGHT / 2;
                box = {
                  text: label.text,
                  tone: label.tone,
                  width: label.width,
                  height: LABEL_HEIGHT,
                  x:
                    label.side === "left"
                      ? end - label.offset - label.width
                      : end + label.offset,
                  y,
                };
              }
            } else if (!label && text && !labelled) {
              // A cycle in a draft: no room was kept, so search for some.
              labelled = true;
              box = {
                text,
                tone,
                width: Math.ceil(textWidth(text, LABEL_SIZE) + 14),
                height: LABEL_HEIGHT,
                x: cx(target) + 8,
                y: target.y - 16 - LABEL_HEIGHT / 2,
              };
            }
            const edge: Edge = {
              id:
                (card?.id ?? steps[f.from].id) +
                ">" +
                target.id +
                (f.limit ? ":limit" : ""),
              from: card?.id ?? blocks[f.from].railCard!().id,
              to: target.id,
              step: steps[f.from].id,
              loops: within,
              route: steps[f.to].id,
              kind: f.limit
                ? "limit"
                : tone === "good" && text
                  ? "good"
                  : "plain",
              path: path.d,
              points: path.points,
              label: box,
            };
            edges.push(edge);
          }
      }
    });
    return self;
  }

  function bend(path: Path, from: Point, u: number, v: number) {
    if (Math.abs(from.x - u) < 0.5) path.line(u, v);
    else {
      const b = (v - from.y) * 0.56;
      path.cubic({ x: from.x, y: from.y + b }, { x: u, y: v - b }, u, v);
    }
  }

  const start = make(
    {
      id: ":start",
      step: "",
      role: "start",
      icon: "start",
      title: startName(definition),
      width: START_WIDTH,
      height: START_HEIGHT,
    },
    false,
  );
  start.width = Math.max(START_WIDTH, Math.min(MAX_WIDTH, neededWidth(start)));
  start.clipped = neededWidth(start) > start.width;
  const top = list(definition.steps ?? [], [], false);
  start.x = -start.width / 2;
  const fork = top.entries.length > 1;
  top.place(0, START_HEIGHT + START_GAP + (fork ? FORK_GAP - ROW_GAP : 0));

  if (!top.entries.length) {
    start.x = -start.width / 2;
    return {
      single,
      sibling,
      cramped,
      picture: {
        ...empty,
        cards: [start],
        bounds: { x: start.x, y: 0, width: start.width, height: start.height },
      },
    };
  }

  for (const target of top.entries) {
    const path = new Path().move(0, START_HEIGHT);
    bend(path, { x: 0, y: START_HEIGHT }, cx(target), target.y);
    const edge: Edge = {
      id: start.id + ">" + target.id,
      from: start.id,
      to: target.id,
      step: "",
      loops: [],
      kind: "plain",
      path: path.d,
      points: path.points,
    };
    edges.push(edge);
  }
  for (const link of internal) {
    const path = new Path().move(cx(link.from), bottom(link.from));
    bend(
      path,
      { x: cx(link.from), y: bottom(link.from) },
      cx(link.to),
      link.to.y,
    );
    const edge: Edge = {
      id: link.from.id + ">" + link.to.id,
      from: link.from.id,
      to: link.to.id,
      step: link.step,
      loops: link.loops,
      kind: "plain",
      path: path.d,
      points: path.points,
    };
    if (link.fork) forks.add(edge);
    edges.push(edge);
  }
  lines.forEach((draw) => draw());
  // Purple where one card fans out or several join.
  const outs = new Map<string, number>();
  const ins = new Map<string, number>();
  for (const e of edges) {
    if (e.kind === "limit") continue;
    outs.set(e.from, (outs.get(e.from) ?? 0) + 1);
    ins.set(e.to, (ins.get(e.to) ?? 0) + 1);
  }
  for (const e of edges)
    if (
      e.kind === "plain" &&
      (forks.has(e) || outs.get(e.from)! > 1 || ins.get(e.to)! > 1)
    )
      e.kind = "fork";
  returns.forEach((draw) => draw());

  // A label goes beside the end of its line, in the room kept for it. If
  // another line crosses that room, it tries the other side and the start
  // of its line.
  const labelFree = (box: Box, self: Edge) =>
    !cards.some((c) => overlaps(box, c)) &&
    !edges.some(
      (e) =>
        e !== self &&
        ((e.label && e.label !== self.label && overlaps(box, e.label)) ||
          e.points.some(
            (p) =>
              p.x > box.x - 2 &&
              p.x < box.x + box.width + 2 &&
              p.y > box.y - 2 &&
              p.y < box.y + box.height + 2,
          )),
    );
  for (const e of edges) {
    if (!e.label || labelFree(e.label, e)) continue;
    const l = e.label;
    const end = e.points.at(-1)!;
    const first = e.points[0];
    const options = [
      { ...l, x: end.x + 8 },
      { ...l, x: end.x - 8 - l.width },
      { ...l, x: first.x + 8, y: first.y + 6 },
      { ...l, x: first.x - 8 - l.width, y: first.y + 6 },
    ];
    const found = options.find((box) => labelFree(box, e));
    if (found) Object.assign(l, found);
  }

  // Tags last, inner Loops first, clear of every line and label.
  tagged.forEach((place) => place());

  const boxes: Box[] = [
    ...cards,
    ...tags,
    ...edges.flatMap((e) => (e.label ? [e.label] : [])),
  ];
  const points = edges.flatMap((e) => e.points);
  const leftEdge = Math.min(
    ...boxes.map((b) => b.x),
    ...points.map((p) => p.x),
  );
  const topEdge = Math.min(...boxes.map((b) => b.y), ...points.map((p) => p.y));
  const rightEdge = Math.max(...boxes.map(right), ...points.map((p) => p.x));
  const bottomEdge = Math.max(...boxes.map(bottom), ...points.map((p) => p.y));
  return {
    single,
    sibling,
    cramped,
    picture: {
      // In reading order: the document, the keyboard and a screen reader
      // follow it.
      cards: cards.sort((p, q) => p.y - q.y || p.x - q.x),
      edges,
      tags,
      bounds: {
        x: leftEdge,
        y: topEdge,
        width: rightEdge - leftEdge,
        height: bottomEdge - topEdge,
      },
    },
  };
}
