import { Canvas } from "../Canvas";
import {
  arrange,
  routes,
  stepKindLabel,
  stepSubtitle,
  humanRouteLabel,
  isInternalStep,
} from "./definition";
import {
  BaseEdge,
  type EdgeProps,
  type Edge,
  Handle,
  Position,
  type XYPosition,
  type Node,
  type NodeProps,
} from "@xyflow/react";

import {
  ChevronRight,
  ChevronDown,
  Bot,
  Terminal,
  Timer,
  Braces,
  GripVertical,
  Users,
  GitPullRequest,
  Repeat,
  Layers,
  FileCode2,
  GitFork,
  ShieldCheck,
} from "lucide-react";
import type { Definition, Step } from "./definition";

export const stepIcons = {
  Agent: Bot,
  Review: Users,
  GitHub: GitPullRequest,
  Command: Terminal,
  Loop: Repeat,
  Subworkflow: Layers,
  TypeScript: FileCode2,
  Deployment: FileCode2,
  Parallel: GitFork,
  Wait: Timer,
  Data: Braces,
};

export function StepSymbol({ step }: { step: Step }) {
  const kind = stepKindLabel(step);
  const Icon = stepIcons[kind];
  return (
    <span className={"ed-symbol kind-" + kind}>
      <Icon />
    </span>
  );
}

type Card = Node<
  { step: Step; active: boolean; open: () => void },
  "editorStep"
>;

function StepCard({ data: { step, active, open } }: NodeProps<Card>) {
  const subtitle = stepSubtitle(step);
  return (
    <div
      className={"ed-card" + (isInternalStep(step) ? " internal" : "")}
      aria-current={active}
    >
      <Handle
        aria-label={"Connect to " + step.id}
        type="target"
        position={Position.Top}
      />
      <StepSymbol step={step} />
      <div>
        <b title={step.name || step.id}>{step.name || step.id}</b>
        <small title={subtitle}>{subtitle}</small>
      </div>
      {step.approval && (
        <span className="ed-approval" title={"Approval · " + step.approval}>
          <ShieldCheck aria-label="Approval required" />
        </span>
      )}
      {step.subworkflow?.file ? (
        <button
          className="nodrag ed-drill"
          aria-label="Open subworkflow"
          title={step.subworkflow.file}
          onClick={(e) => {
            e.stopPropagation();
            open();
          }}
        >
          Open →
        </button>
      ) : (
        <GripVertical />
      )}
      <Handle
        aria-label={"Connect from " + step.id}
        type="source"
        position={Position.Bottom}
      />
    </div>
  );
}
type Group = Node<
  { name: string; collapsed: boolean; count: number; toggle: () => void },
  "editorGroup"
>;
function GroupCard({
  data: { name, collapsed, count, toggle },
}: NodeProps<Group>) {
  return (
    <div className="ed-group">
      <button
        className="nodrag"
        onClick={toggle}
        aria-label={(collapsed ? "Expand " : "Collapse ") + name}
      >
        {collapsed ? <ChevronRight /> : <ChevronDown />}
        {name} · {count} Steps
      </button>
      {collapsed && (
        <>
          <Handle
            type="source"
            position={Position.Bottom}
            isConnectable={false}
          />
          <Handle type="target" position={Position.Top} isConnectable={false} />
        </>
      )}
    </div>
  );
}
// Long fallbacks skip several rows. Route them beside the cards, keeping
// the label near the step that can fail, even for a shared recovery target.
function RecoveryEdge({
  sourceX,
  sourceY,
  targetX,
  targetY,
  label,
  id,
  data,
}: EdgeProps<Edge<{ left: number; right: number }>>) {
  const side = targetX > sourceX ? data!.right : data!.left;
  const start = sourceY + 22;
  const end = targetY - 18;
  const path = `M${sourceX},${sourceY} V${start} H${side} V${end} H${targetX} V${targetY}`;
  return (
    <BaseEdge
      id={id}
      path={path}
      label={label}
      labelX={(sourceX + side) / 2}
      labelY={start}
      labelBgBorderRadius={5}
    />
  );
}
const edgeTypes = { recovery: RecoveryEdge };
const nodeTypes = { editorStep: StepCard, editorGroup: GroupCard };

function box(width: number, height: number) {
  return {
    width,
    height,
    measured: { width, height },
    handles: [
      {
        type: "target" as const,
        position: Position.Top,
        x: width / 2 - 5,
        y: -5,
        width: 10,
        height: 10,
      },
      {
        type: "source" as const,
        position: Position.Bottom,
        x: width / 2 - 5,
        y: height - 5,
        width: 10,
        height: 10,
      },
    ],
  };
}

interface Props {
  draft: Definition;
  keyOnly: boolean;
  onOpenSubworkflow: (step: Step) => void;
  selected: string;
  select: (id: string, routes?: boolean) => void;
  connect: (source: string, target: string) => void;
  edit: (draft: Definition, dragging?: boolean) => void;
}

// Bypass hidden helpers only in the view. Keep branch conditions and
// recovery paths, and stop walking at cycles in unfinished drafts.
function visibleRoutes(step: Step, hidden: Map<string, Step>) {
  type Hop = ReturnType<typeof routes>[number];
  const label = (edge: Hop) =>
    edge.when || edge.metadata?.label || edge.fallbackKind
      ? humanRouteLabel(edge, edge.fallbackKind)
      : undefined;
  return routes(step).flatMap((first) => {
    const seen = new Set<string>();
    const pending = [first];
    const result: Hop[] = [];
    for (const edge of pending) {
      const helper = hidden.get(edge.to);
      if (!helper) {
        result.push(edge);
        continue;
      }
      if (seen.has(helper.id)) continue;
      seen.add(helper.id);
      for (const next of routes(helper)) {
        if (next.to === step.id) continue;
        pending.push({
          to: next.to,
          fallbackKind: edge.fallbackKind ?? next.fallbackKind,
          metadata: {
            label: [label(edge), label(next)].filter(Boolean).join(" · "),
          },
        });
      }
    }
    return result;
  });
}

export function Graph({
  draft,
  selected,
  select,
  connect,
  edit,
  keyOnly,
  onOpenSubworkflow,
}: Props) {
  const folded = Array.isArray(draft.layout?.collapsedGroups)
    ? draft.layout.collapsedGroups
    : [];
  // Reveal an overview selection without changing its saved group state.
  const selectedGroup = draft.steps.find((s) => s.id === selected)?.position
    ?.editorGroup;
  const isCollapsed = (name: string) =>
    name !== selectedGroup && folded.includes(name);
  const groups = new Map<string, Card[]>();
  const nodes: (Group | Card)[] = [];
  const proxy = new Map<string, string>();
  const hidden = new Map<string, Step>();
  if (keyOnly)
    for (const step of draft.steps) {
      if (isInternalStep(step)) hidden.set(step.id, step);
    }
  const visible = draft.steps.filter((step) => !hidden.has(step.id));
  const paths = visible.map((step) => ({
    id: step.id,
    next: visibleRoutes(step, hidden),
  }));
  const positions = arrange(paths);
  for (const step of visible) {
    const { x, y, editorGroup } = step.position ?? {};
    const fallback = positions.get(step.id)!;
    const position = {
      x: typeof x === "number" ? x : fallback.x,
      y: typeof y === "number" ? y : fallback.y,
    };
    positions.set(step.id, position);
    const card: Card = {
      id: step.id,
      ariaLabel: "Step " + step.id,
      type: "editorStep",
      ...box(222, 60),
      position,
      data: {
        step,
        active: selected === step.id,
        open: () => onOpenSubworkflow(step),
      },
    };
    if (typeof editorGroup === "string" && editorGroup) {
      const members = groups.get(editorGroup) ?? [];
      members.push(card);
      groups.set(editorGroup, members);
      if (isCollapsed(editorGroup)) {
        proxy.set(step.id, ":" + editorGroup);
        continue;
      }
    }
    nodes.push(card);
  }
  for (const [name, members] of groups) {
    const collapsed = isCollapsed(name);
    const xs = members.map((m) => m.position.x),
      ys = members.map((m) => m.position.y);
    const x = Math.min(...xs) - 14,
      y = Math.min(...ys) - 40;
    const id = ":" + name;
    positions.set(id, { x, y });
    function toggle() {
      const collapsedGroups = collapsed
        ? folded.filter((g) => g !== name)
        : [...folded, name];
      if (collapsed || !folded.includes(name))
        edit({ ...draft, layout: { ...draft.layout, collapsedGroups } });
      if (!collapsed && members.some((m) => m.id === selected)) select("");
    }
    nodes.unshift({
      type: "editorGroup",
      id,
      position: { x, y },
      zIndex: collapsed ? 0 : -1,
      ...box(
        collapsed ? 250 : Math.max(...xs) + 236 - x,
        collapsed ? 42 : Math.max(...ys) + 74 - y,
      ),
      data: { name, collapsed, count: members.length, toggle },
    });
  }
  const left = Math.min(...nodes.map((n) => n.position.x)) - 28;
  const right = Math.max(...nodes.map((n) => n.position.x + n.width!)) + 28;
  const edges = paths.flatMap(({ id, next }) =>
    next.flatMap((edge, i) => {
      const source = proxy.get(id) ?? id,
        target = proxy.get(edge.to) ?? edge.to;
      if (source === target && proxy.has(id)) return [];
      const recovery = edge.fallbackKind && edge.fallbackKind !== "loop";
      const label = humanRouteLabel(edge, edge.fallbackKind);
      return [
        {
          id: id + ":" + i,
          source,
          target,
          data: { step: id, left, right },
          type: recovery ? "recovery" : "default",
          className: recovery ? "ed-recovery" : "ed-route",
          label:
            !i && label === "Otherwise" && !edge.metadata?.label
              ? undefined
              : label,
          labelBgBorderRadius: 5,
        },
      ];
    }),
  );
  return (
    <div className="ed-stage">
      {!nodes.length ? (
        <strong>
          {draft.steps.length
            ? "Only internal steps · Select All steps"
            : "Add your first Step"}
        </strong>
      ) : (
        <Canvas
          nodes={nodes}
          nodeTypes={nodeTypes}
          edgeTypes={edgeTypes}
          edges={edges}
          onNodesChange={(changes) => {
            let dragging = false;
            const moved = new Map<string, XYPosition>();
            for (const change of changes) {
              if (change.type !== "position" || !change.position) continue;
              dragging = !!change.dragging;
              const { id, position } = change;
              if (id.startsWith(":")) {
                const start = positions.get(id)!;
                for (const card of groups.get(id.slice(1)) ?? []) {
                  moved.set(card.id, {
                    x: card.position.x + position.x - start.x,
                    y: card.position.y + position.y - start.y,
                  });
                }
              } else moved.set(id, position);
            }
            if (moved.size)
              edit(
                {
                  ...draft,
                  steps: draft.steps.map((s) =>
                    moved.has(s.id)
                      ? {
                          ...s,
                          position: { ...s.position, ...moved.get(s.id) },
                        }
                      : s,
                  ),
                },
                dragging,
              );
          }}
          onConnect={(c) => connect(c.source, c.target)}
          onEdgeClick={(_, e) => select(e.data!.step, true)}
          onNodeClick={(_, node) => {
            if (node.type === "editorStep") select(node.id);
          }}
          onPaneClick={() => select("")}
        />
      )}
    </div>
  );
}
