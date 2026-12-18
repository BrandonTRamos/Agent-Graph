import {
  createContext,
  memo,
  useContext,
  useEffect,
  useEffectEvent,
  useMemo,
  useState,
} from "react";
import { ReviewGraph, reviews } from "./ReviewRound";
import { Canvas } from "./Canvas";
import {
  Controls,
  ReactFlow,
  Handle,
  Position,
  type Node,
  type NodeProps,
  type Edge,
} from "@xyflow/react";

import {
  Bot,
  Users,
  GitPullRequest,
  Timer,
  Terminal,
  Repeat,
  FileCode2,
  GitFork,
  Braces,
  ShieldCheck,
  ArrowRight,
  ChevronRight,
} from "lucide-react";
import { ParallelBranches, capacity } from "./ParallelBranches";
import { redact, restricted } from "./evidence";
import { capitalize, latest, reason, stateOf, Status } from "./presentation";
import type { Run, Activity, Step } from "./service";

import {
  edgeLabel,
  hidden,
  isInternalStepDef,
  reviewBranch,
  latestPass,
  loopLimit,
  metadataSummary,
  stepKind,
  stepSummary,
  stepTitle,
  type DrillLevel,
  type RichDefinition,
  type StepKind,
} from "./stepMeta";
import "./runGraph.css";

function definitions(run: Run): RichDefinition[] {
  return (run.snapshot?.definition.steps ?? run.steps).filter(
    (d) => !hidden(d),
  ) as RichDefinition[];
}

function targetsOf(step: RichDefinition) {
  const destinations = new Set(
    step.next?.filter((e) => !hidden(e)).map((edge) => edge.to),
  );
  if (step.loop?.fallback) destinations.add(step.loop.fallback);
  for (const rule of Object.values(step.recovery ?? {})) {
    if (rule.fallback) destinations.add(rule.fallback);
  }
  return destinations;
}

function localRoute(e: Activity) {
  return (
    e.kind === "routed" && !e.callPath?.length && !e.branchId && !restricted(e)
  );
}

export function pauseReason(root: Run) {
  if (root.authorization?.pending) return "Waiting for human approval.";
  if (root.loopPause) return "Loop limit reached.";
}

export function skipReason(
  run: Run,
  step: Step,
  events: Activity[],
  root = run,
) {
  if (step.attempts.length) return "Restricted";
  const upstream = definitions(run).filter(
    (source) =>
      run.steps.some((s) => s.id === source.id && !restricted(s)) &&
      targetsOf(source).has(step.id),
  );
  const route = events
    .filter(
      (e) => localRoute(e) && upstream.some((source) => source.id === e.stepId),
    )
    .at(-1);
  if (route && route.to !== step.id)
    return redact(
      `${route.stepId} selected ${route.to ?? "End"} instead of ${step.id}.`,
    );
  if (run.status === "cancelled")
    return "Run cancelled before this Step started.";
  if (run.status === "paused")
    return (
      pauseReason(root) ?? "Paused. Resume to allow the next Step to start."
    );
  if (run.status === "failed") return "Run failed before this Step started.";
  if (run.status === "succeeded")
    return "Skipped. No active path reached this Step.";
  if (run.seconds && step.id === "report")
    return "Waiting for the timer to finish.";
  return upstream.length
    ? "Waiting for " + upstream.map((s) => stepTitle(s)).join(", ")
    : "Waiting to start";
}

const icons = {
  agent: Bot,
  review: Users,
  command: Terminal,
  github: GitPullRequest,
  loop: Repeat,
  typescript: FileCode2,
  deployment: FileCode2,
  parallel: GitFork,
  wait: Timer,
  data: Braces,
};
type OpenGraph = (stepId: string, iteration: number) => void;
const Selection = createContext({
  selected: "",
  select: (_id: string) => {},
  open: (() => {}) as OpenGraph,
});
type Card = Node<
  {
    name: string;
    kind: StepKind;
    status: string;
    detail: string;
    internal: boolean;
    approval: boolean;
    pass?: number;
  },
  "step"
>;
type Stage = Node<{ name: string }, "stage">;

function StepCard({ data, id }: NodeProps<Card>) {
  const { selected, select, open } = useContext(Selection);
  const Icon = icons[data.kind];
  return (
    <>
      <Handle type="target" position={Position.Top} />
      <div
        className={
          "step nodrag kind-" + data.kind + (data.internal ? " internal" : "")
        }
        aria-current={selected === id}
      >
        <button
          className="step-main"
          aria-label={data.name}
          aria-current={selected === id}
          onClick={() => select(id)}
          title={data.name + " · " + data.detail}
        >
          <span className="symbol">
            <Icon />
            {data.approval && (
              <ShieldCheck aria-label="Approval required" className="gate" />
            )}
          </span>
          <span className="copy">
            <b>{data.name}</b>
            <small>{data.detail}</small>
          </span>
          <Status value={data.status} />
        </button>
        {data.pass && (
          <button className="open-inner" onClick={() => open(id, data.pass!)}>
            Inspect inner steps <ArrowRight />
          </button>
        )}
      </div>
      <Handle type="source" position={Position.Bottom} />
    </>
  );
}
function StageFrame({ data }: NodeProps<Stage>) {
  return <div className="run-stage">{data.name}</div>;
}
const nodeTypes = { step: StepCard, stage: StageFrame };

function shortLabel(label: string) {
  if (label.length <= 28) return label;
  const parts = label.split(" · ");
  const ends = parts[0] + " · " + parts.at(-1);
  if (ends.length <= 28) return ends;
  if (parts.length > 1 && parts.at(-1)!.length <= 28) return parts.at(-1)!;
  return label.slice(0, 27) + "…";
}

type Link = { to: string; active: boolean; label?: string };

// Walk each hidden junction once per activation state. A highlighted shortcut
// requires an unbroken selected path, even where two branches reconverge.
export function graphEdges(
  run: Run,
  graph: RichDefinition[],
  events: Activity[],
  visible: Set<string>,
) {
  const steps = new Map(run.steps.map((s) => [s.id, s]));
  const routes = new Map(
    events.filter(localRoute).map((e) => [e.stepId, e.to]),
  );
  const implicit = !run.snapshot && !graph.some((d) => d.next);
  const outgoing = new Map<string, Link[]>();
  graph.forEach((source, i) => {
    const targets = targetsOf(source);
    if (implicit && graph[i + 1]) targets.add(graph[i + 1].id);
    const links: Link[] = [];
    for (const to of targets) {
      const target = steps.get(to);
      if (!target) continue;
      const category = Object.entries(source.recovery ?? {}).find(
        ([, rule]) => rule.fallback === to,
      )?.[0];
      const active = routes.has(source.id)
        ? routes.get(source.id) === to
        : !!latest(target) &&
          stateOf(run, steps.get(source.id)!) === "succeeded";
      links.push({ to, active, label: edgeLabel(source, to, category) });
    }
    outgoing.set(source.id, links);
  });
  const edges: Edge[] = [];
  for (const source of visible) {
    const queue = [...(outgoing.get(source) ?? [])];
    const seen = new Set<string>();
    const destinations = new Map<string, Link>();
    for (const link of queue) {
      if (visible.has(link.to)) {
        const existing = destinations.get(link.to);
        if (!existing || (link.active && !existing.active))
          destinations.set(link.to, link);
        else if (
          existing.active === link.active &&
          link.label &&
          existing.label !== link.label
        )
          existing.label = [existing.label, link.label]
            .filter(Boolean)
            .join(" or ");
        continue;
      }
      const key = link.to + ":" + link.active;
      if (seen.has(key)) continue;
      seen.add(key);
      for (const next of outgoing.get(link.to) ?? []) {
        if (next.to === source) continue;
        queue.push({
          to: next.to,
          active: link.active && next.active,
          label: [link.label, next.label].filter(Boolean).join(" · "),
        });
      }
    }
    for (const { to, active, label } of destinations.values()) {
      edges.push({
        id: JSON.stringify([source, to]),
        source,
        target: to,
        type: "smoothstep",
        label: label || undefined,
        className: active ? "route-taken" : "route-pending",
        labelBgBorderRadius: 5,
        labelBgPadding: [5, 3],
      });
    }
  }
  return edges;
}

// Watch replaces the whole Run on every output line. Keep the graph mounted
// unless a rendered property changes. Selection and callbacks travel by context.
const ExecutionCanvas = memo(
  function ExecutionCanvas({
    runId,
    nodes,
    edges,
  }: {
    runId?: number;
    nodes: (Card | Stage)[];
    edges: Edge[];
  }) {
    const props = {
      nodes,
      edges: edges.map((edge) => {
        const label = edge.label;
        if (typeof label !== "string" || label.length <= 28) return edge;
        return {
          ...edge,
          ariaLabel: label,
          label: (
            <tspan>
              <title>{label}</title>
              {shortLabel(label)}
            </tspan>
          ),
        };
      }),
      nodeTypes,
      onlyRenderVisibleElements: nodes.length > 100,
    };
    // Calls share their parent's run ID. Fit temporary views independently so
    // their pan/zoom never overwrites the saved top-level canvas.
    if (runId === undefined)
      return (
        <ReactFlow
          {...props}
          fitView
          fitViewOptions={{ maxZoom: 1, padding: 0.08 }}
          minZoom={0.1}
          nodesDraggable={false}
          nodesConnectable={false}
          elementsSelectable={false}
          nodesFocusable={false}
          edgesFocusable={false}
          deleteKeyCode={null}
        >
          <Controls showInteractive={false} orientation="horizontal" />
        </ReactFlow>
      );
    return <Canvas {...props} runId={runId} />;
  },
  (a, b) =>
    a.runId === b.runId &&
    JSON.stringify(a.nodes) === JSON.stringify(b.nodes) &&
    JSON.stringify(a.edges) === JSON.stringify(b.edges),
);

function Navigation({
  rootName,
  levels,
  jump,
  pass,
}: {
  rootName: string;
  levels: DrillLevel[];
  jump: (depth: number) => void;
  pass: (iteration: number) => void;
}) {
  const current = levels.at(-1);
  if (!current) return null;
  const { step, def, iteration } = current;
  const calls = step.iterations ?? [];
  return (
    <div className="run-nav">
      <div className="run-crumbs" aria-label="Workflow path">
        <button onClick={() => jump(0)}>{rootName}</button>
        {levels.map((level, i) => (
          <span key={i}>
            <ChevronRight />
            {level === current ? (
              <b>{stepTitle(level.def, level.step)}</b>
            ) : (
              <button onClick={() => jump(i + 1)}>
                {stepTitle(level.def, level.step)}
              </button>
            )}
          </span>
        ))}
      </div>
      {(def?.loop || calls.length > 1) && (
        <>
          <div className="pass-list">
            {calls.map((call, i) =>
              restricted(call) ? null : (
                <button
                  key={i}
                  aria-pressed={iteration === i + 1}
                  onClick={() => pass(i + 1)}
                >
                  <span className={"status " + call.status}>
                    <i />
                  </span>
                  Pass {i + 1} · {capitalize(call.status)}
                </button>
              ),
            )}
          </div>
          <small>
            {calls.length} / {loopLimit(def, step)} passes
          </small>
        </>
      )}
    </div>
  );
}

export function RunGraph({
  focus,
  root,
  run,
  events,
  selected,
  select,
  rootName,
  levels,
  jump,
  pass,
  onDrillIn,
}: {
  focus?: Activity;
  root: Run;
  run: Run;
  events: Activity[];
  selected: string;
  select: (id: string) => void;
  rootName: string;
  levels: DrillLevel[];
  jump: (depth: number) => void;
  pass: (iteration: number) => void;
  onDrillIn: OpenGraph;
}) {
  const [all, showAll] = useState(false);
  const selection = useMemo(
    () => ({ selected, select, open: onDrillIn }),
    [selected, select, onDrillIn],
  );
  const steps = new Map(run.steps.map((step) => [step.id, step]));
  const graph = definitions(run).filter((d) => steps.has(d.id));
  const internal = new Set(
    // Legacy Watch frames contain only runtime steps and no routing definitions.
    graph
      .filter(
        (d) =>
          (run.snapshot || d.metadata || d.result) &&
          isInternalStepDef(d, stepKind(d, steps.get(d.id))),
      )
      .map((d) => d.id),
  );
  const pending = root.authorization?.pending;
  const visible = graph.filter(
    ({ id, approval }) =>
      all ||
      !internal.has(id) ||
      id === selected ||
      id === pending?.stepId ||
      id === pending?.call?.stepId ||
      id === root.loopPause?.stepId ||
      (run.status === "paused" && !!approval) ||
      ["running", "failed", "paused"].includes(stateOf(run, steps.get(id)!)),
  );
  const move = useEffectEvent((event: KeyboardEvent) => {
    if (
      !event.altKey ||
      !["ArrowUp", "ArrowDown"].includes(event.key) ||
      document.querySelector("dialog[open]")
    )
      return;
    event.preventDefault();
    const index = visible.findIndex((s) => s.id === selected);
    const target = visible[index + (event.key === "ArrowUp" ? -1 : 1)];
    if (target) select(target.id);
  });
  useEffect(() => {
    window.addEventListener("keydown", move);
    return () => window.removeEventListener("keydown", move);
  }, []);
  const edges = graphEdges(
    run,
    graph,
    events,
    new Set(visible.map((d) => d.id)),
  );
  const next = new Map(visible.map((d) => [d.id, [] as { to: string }[]]));
  for (const e of edges) next.get(e.source)!.push({ to: e.target });
  const positions = arrange(
    visible.map(({ id }) => ({ id, next: next.get(id) })),
  );
  // Allow room for each stage header and for taller call cards. Inside a
  // stage, keep the rows close enough that a pass still fits the viewport.
  const rows = new Map<number, { height: number; groups: Set<string> }>();
  const sizes = new Map<string, { pass?: number; height: number }>();
  for (const def of visible) {
    const rank = positions.get(def.id)!.y;
    const row = rows.get(rank) ?? { height: 0, groups: new Set<string>() };
    const call = def.parallel
      ? undefined
      : latestPass(steps.get(def.id)!, run.snapshot?.children?.[def.id]);
    const height = (internal.has(def.id) ? 50 : 66) + (call ? 32 : 0);
    sizes.set(def.id, { pass: call, height });
    row.height = Math.max(row.height, height);
    if (def.position?.editorGroup) row.groups.add(def.position.editorGroup);
    rows.set(rank, row);
  }
  let y = 0;
  let previous = new Set<string>();
  const offsets = new Map<number, number>();
  for (const rank of Array.from(rows.keys()).sort((a, b) => a - b)) {
    const row = rows.get(rank)!;
    if ([...row.groups].some((name) => !previous.has(name))) y += 50;
    offsets.set(rank, y);
    y += row.height + 54;
    previous = row.groups;
  }
  const groups = new Map<string, Card[]>();
  const cards: Card[] = visible.map((def) => {
    const step = steps.get(def.id)!;
    const child = run.snapshot?.children?.[step.id];
    const fallback = positions.get(step.id)!;
    const compact = internal.has(step.id);
    const { pass: iteration, height } = sizes.get(def.id)!;
    const detail = stepSummary(def, step, child);
    const live =
      iteration && step.iterations?.length && metadataSummary(def)
        ? stepSummary({ ...def, metadata: undefined }, step, child)
        : undefined;
    const extra =
      reason(latest(step)) ??
      (step.parallel && !restricted(step.parallel)
        ? capacity(step.parallel)
        : undefined);
    const pos = graph.length === visible.length ? def.position : undefined;
    const card: Card = {
      id: step.id,
      type: "step",
      width: 320,
      initialHeight: height,
      position: {
        x: typeof pos?.x === "number" ? pos.x * 1.48 : fallback.x * 1.48,
        y: typeof pos?.y === "number" ? pos.y * 1.4 : offsets.get(fallback.y)!,
      },
      data: {
        name: stepTitle(def, step),
        kind: stepKind(def, step),
        status: stateOf(run, step),
        detail: [extra, live, detail].filter(Boolean).join(" · "),
        internal: compact,
        approval: !!def.approval,
        pass: iteration,
      },
    };
    const group = def.position?.editorGroup;
    if (typeof group === "string" && group) {
      const members = groups.get(group) ?? [];
      members.push(card);
      groups.set(group, members);
    }
    return card;
  });
  const frames: Stage[] = Array.from(groups, ([name, members]) => {
    const x = Math.min(...members.map((c) => c.position.x)) - 14;
    const y = Math.min(...members.map((c) => c.position.y)) - 38;
    return {
      id: ":" + name,
      type: "stage",
      data: { name: redact(name) },
      position: { x, y },
      zIndex: -1,
      selectable: false,
      draggable: false,
      focusable: false,
      width: Math.max(...members.map((c) => c.position.x + c.width!)) + 14 - x,
      height:
        Math.max(...members.map((c) => c.position.y + c.initialHeight!)) +
        14 -
        y,
    };
  });
  const batch = steps.get(selected)?.parallel;
  const stream = events.filter((e) => e.stepId === selected);
  const lastReview = reviews(stream).at(-1);
  const branch =
    focus?.stepId === selected && focus.branchId
      ? reviewBranch(focus)
      : lastReview && reviewBranch(lastReview);
  return (
    <div className="canvas run-canvas">
      <div className="row execution-heading">
        <h3 className="copy" title="Alt + ↑ or ↓ to switch Steps">
          Execution
        </h3>
        {!!internal.size && (
          <div className="step-filter">
            <button aria-pressed={!all} onClick={() => showAll(false)}>
              Key steps
            </button>
            <button aria-pressed={all} onClick={() => showAll(true)}>
              All steps ({graph.length})
            </button>
          </div>
        )}
        <small>
          {run.steps.filter((s) => stateOf(run, s) === "succeeded").length} /{" "}
          {run.steps.length} complete
        </small>
      </div>
      <Navigation {...{ rootName, levels, jump, pass }} />
      <Selection.Provider value={selection}>
        <ExecutionCanvas
          key={String(all)}
          runId={levels.length || all ? undefined : run.id}
          nodes={[...frames, ...cards]}
          edges={edges}
        />
      </Selection.Provider>
      {branch !== undefined && (
        <ReviewGraph
          stream={stream.filter((e) => reviewBranch(e) === branch)}
        />
      )}
      {batch && !restricted(batch) && (
        <ParallelBranches batch={batch} status={run.status} />
      )}
    </div>
  );
}

// Rank Steps once every incoming path is accounted for. Unconnected or
// cyclic Steps get their own rows. Ticket #64 replaces this layout with the
// editor's presentation module.
function arrange(steps: { id: string; next?: { to: string }[] }[]) {
  const incoming = new Map(steps.map((s) => [s.id, 0]));
  const lookup = new Map(steps.map((s) => [s.id, s]));
  for (const step of steps)
    for (const { to } of step.next ?? [])
      incoming.set(to, (incoming.get(to) ?? 0) + 1);
  const rows: (typeof steps)[] = [];
  let ready = steps.filter((s) => !incoming.get(s.id));
  while (ready.length) {
    rows.push(ready);
    const next: typeof steps = [];
    for (const s of ready)
      for (const { to } of s.next ?? []) {
        const count = incoming.get(to)! - 1;
        incoming.set(to, count);
        if (!count && lookup.has(to)) next.push(lookup.get(to)!);
      }
    ready = next;
  }
  for (const s of steps) if (incoming.get(s.id)) rows.push([s]);
  const positions = new Map<string, { x: number; y: number }>();
  rows.forEach((row, r) =>
    row.forEach((s, i) =>
      positions.set(s.id, { x: (i - (row.length - 1) / 2) * 252, y: r * 120 }),
    ),
  );
  return positions;
}
