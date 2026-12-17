import { createContext, memo, useContext } from "react";
import { ReviewGraph } from "./ReviewRound";
import { Canvas } from "./Canvas";
import { arrange } from "./editor/definition";
import {
  Handle,
  Position,
  type Node,
  type NodeProps,
  type Edge,
} from "@xyflow/react";

import { Timer, Terminal } from "lucide-react";
import { ParallelBranches, capacity } from "./ParallelBranches";
import { restricted } from "./evidence";
import { capitalize, latest, reason, stateOf, Status } from "./presentation";
import type { Run, Activity, Step, Definition } from "./service";

function definitions(run: Run) {
  return run.snapshot?.definition.steps ?? run.steps;
}

function targetsOf(step: Definition) {
  const destinations = new Set(step.next?.map((edge) => edge.to));
  if (step.loop?.fallback) destinations.add(step.loop.fallback);
  for (const rule of Object.values(step.recovery ?? {})) {
    if (rule.fallback) destinations.add(rule.fallback);
  }
  return destinations;
}

export function skipReason(run: Run, step: Step, events: Activity[]) {
  if (step.attempts.length) return "Restricted";
  const upstream = definitions(run).filter((source) =>
    targetsOf(source).has(step.id),
  );
  const route = events
    .filter(
      (e) =>
        e.kind === "routed" &&
        !e.callPath &&
        !restricted(e) &&
        upstream.some((source) => source.id === e.stepId),
    )
    .at(-1);
  if (route && route.to !== step.id)
    return `${route.stepId} selected ${route.to ?? "End"} instead of ${step.id}.`;
  if (run.status === "cancelled")
    return "Run cancelled before this Step started.";
  if (run.authorization?.pending) return "Waiting for human approval.";
  if (run.loopPause) return "Loop limit reached.";
  if (run.status === "paused")
    return "Paused. Resume to allow the next Step to start.";
  if (run.status === "failed") return "Run failed before this Step started.";
  if (run.status === "succeeded")
    return "Skipped. No active path reached this Step.";
  if (run.seconds && step.id === "report")
    return "Waiting for the timer to finish.";
  return upstream.length
    ? "Waiting for " + upstream.map((s) => s.id).join(", ")
    : "Waiting to start";
}

const SelectedStep = createContext("");

type Card = Node<
  {
    name: string;
    status: string;
    detail?: string;
    select: (id: string) => void;
  },
  "step"
>;
function StepCard({ data, id }: NodeProps<Card>) {
  return (
    <>
      <Handle type="target" position={Position.Top} />
      <button
        className="step nodrag"
        aria-label={data.name}
        aria-current={useContext(SelectedStep) === id}
        onClick={() => data.select(id)}
      >
        <span className="symbol">
          {id === "wait" ? <Timer /> : <Terminal />}
        </span>
        <span className="copy">
          <b>{data.name}</b>
          <small>{data.detail}</small>
        </span>
        <Status value={data.status} />
      </button>
      <Handle type="source" position={Position.Bottom} />
    </>
  );
}
const nodeTypes = { step: StepCard };

// Watch replaces the entire Run even for a single line of terminal output.
// Compare only what we draw so that these messages do not remeasure the graph.
const ExecutionCanvas = memo(
  function ExecutionCanvas(props: {
    runId: number;
    nodes: Card[];
    edges: Edge[];
  }) {
    return (
      <Canvas
        {...props}
        nodeTypes={nodeTypes}
        onlyRenderVisibleElements={props.nodes.length > 100}
      />
    );
  },
  (a, b) =>
    a.runId === b.runId &&
    a.nodes.length === b.nodes.length &&
    a.edges.length === b.edges.length &&
    a.nodes.every((node, i) => {
      const other = b.nodes[i];
      return (
        node.id === other.id &&
        node.width === other.width &&
        node.position.x === other.position.x &&
        node.position.y === other.position.y &&
        node.data.name === other.data.name &&
        node.data.status === other.data.status &&
        node.data.detail === other.data.detail &&
        node.data.select === other.data.select
      );
    }) &&
    a.edges.every(
      (edge, i) =>
        edge.id === b.edges[i].id &&
        edge.style?.stroke === b.edges[i].style?.stroke,
    ),
);

export function RunGraph({
  run,
  events,
  selected,
  select,
}: {
  run: Run;
  events: Activity[];
  selected: string;
  select: (id: string) => void;
}) {
  const steps = new Map(run.steps.map((step) => [step.id, step]));
  const graph = definitions(run).filter((def) => steps.has(def.id));
  const routes = new Map(
    events
      .filter((e) => e.kind === "routed" && !e.callPath && !restricted(e))
      .map((e) => [e.stepId, e.to]),
  );
  const edges: Edge[] = [];

  const implicit = !run.snapshot && !graph.some((def) => def.next);
  for (const [i, source] of graph.entries()) {
    const targets =
      implicit && graph[i + 1] ? [graph[i + 1].id] : targetsOf(source);
    for (const to of targets) {
      const target = steps.get(to);
      if (!target) continue;
      const active = routes.has(source.id)
        ? routes.get(source.id) === to
        : !!latest(target) &&
          stateOf(run, steps.get(source.id)!) === "succeeded";
      edges.push({
        id: JSON.stringify([source.id, to]),
        source: source.id,
        target: to,
        type: "smoothstep",
        style: {
          stroke: active ? "#987fe0" : "#525562",
          strokeDasharray: active ? undefined : "4 3",
        },
      });
    }
  }
  const positions = arrange(
    implicit
      ? graph.map((def, i) => ({
          ...def,
          next: graph[i + 1] ? [{ to: graph[i + 1].id }] : [],
        }))
      : graph,
  );
  const levels = new Map<number, number>();
  for (const { y } of positions.values())
    levels.set(y, (levels.get(y) ?? 0) + 1);
  const nodes: Card[] = graph.map((def) => {
    const step = steps.get(def.id)!;
    const fallback = positions.get(step.id)!;
    const parallel = levels.get(fallback.y)! > 1;
    const width = parallel ? 212 : 275;
    return {
      id: step.id,
      type: "step",
      width,
      // An approval can replace the controlled nodes before the first resize
      // callback. Seed both dimensions so the cards stay visible until measured.
      initialHeight: parallel ? 82 : 54,
      position: {
        x: def.position?.x ?? fallback.x + (222 - width) / 2,
        y: def.position?.y ?? fallback.y,
      },
      className: parallel ? "parallel" : "",
      data: {
        name: def.name ?? capitalize(step.id),
        status: stateOf(run, step),
        detail:
          reason(latest(step)) ??
          (step.parallel && !restricted(step.parallel)
            ? capacity(step.parallel)
            : undefined),
        select,
      },
    };
  });
  const batch = steps.get(selected)?.parallel;
  return (
    <div className="canvas">
      <div className="row">
        <h3 className="copy" title="Alt + ↑ or ↓ to switch Steps">
          Execution
        </h3>
        <small>
          {run.steps.filter((s) => stateOf(run, s) === "succeeded").length} /{" "}
          {run.steps.length} complete
        </small>
      </div>
      <SelectedStep.Provider value={selected}>
        <ExecutionCanvas runId={run.id} nodes={nodes} edges={edges} />
      </SelectedStep.Provider>
      <ReviewGraph stream={events.filter((e) => e.stepId === selected)} />
      {batch && !restricted(batch) && (
        <ParallelBranches batch={batch} status={run.status} />
      )}
    </div>
  );
}
