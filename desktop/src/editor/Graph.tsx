import { arrange, routes } from "./definition";
import {
  ReactFlow,
  Handle,
  Position,
  Controls,
  type XYPosition,
  type Node,
  type NodeProps,
} from "@xyflow/react";
import "@xyflow/react/dist/style.css";
import {
  ChevronRight,
  ChevronDown,
  Bot,
  Terminal,
  Timer,
  Braces,
  GripVertical,
} from "lucide-react";
import type { Definition, Step } from "./definition";

type Card = Node<{ step: Step; active: boolean }, "editorStep">;

function StepCard({ data: { step, active } }: NodeProps<Card>) {
  return (
    <div className="ed-card" aria-current={active}>
      <Handle
        aria-label={"Connect to " + step.id}
        type="target"
        position={Position.Top}
      />
      <span className="ed-symbol">
        {step.agent ? (
          <Bot />
        ) : step.command ? (
          <Terminal />
        ) : step.waitSeconds ? (
          <Timer />
        ) : (
          <Braces />
        )}
      </span>
      <div>
        <b>{step.name || step.id}</b>
        <small>
          {step.loop
            ? "Loop"
            : step.subworkflow
              ? "Subworkflow"
              : step.agent
                ? "Agent"
                : step.github
                  ? "GitHub"
                  : step.typescript
                    ? step.profile === "deployment"
                      ? "Deployment"
                      : "TypeScript"
                    : step.command
                      ? "Command"
                      : step.parallel
                        ? "Parallel"
                        : step.waitSeconds
                          ? step.waitSeconds + " s"
                          : "Data"}{" "}
          · {step.id}
        </small>
      </div>
      <GripVertical />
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
  selected: string;
  select: (id: string, routes?: boolean) => void;
  connect: (source: string, target: string) => void;
  edit: (draft: Definition, dragging?: boolean) => void;
}

export function Graph({ draft, selected, select, connect, edit }: Props) {
  const folded = Array.isArray(draft.layout?.collapsedGroups)
    ? draft.layout.collapsedGroups
    : [];
  const groups = new Map<string, Card[]>();
  const nodes: (Group | Card)[] = [];
  const proxy = new Map<string, string>();
  const positions = arrange(draft.steps);
  for (const step of draft.steps) {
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
      data: { step, active: selected === step.id },
    };
    if (typeof editorGroup === "string" && editorGroup) {
      const members = groups.get(editorGroup) ?? [];
      members.push(card);
      groups.set(editorGroup, members);
      if (folded.includes(editorGroup)) {
        proxy.set(step.id, ":" + editorGroup);
        continue;
      }
    }
    nodes.push(card);
  }
  for (const [name, members] of groups) {
    const collapsed = folded.includes(name);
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
  const edges = draft.steps.flatMap(
    (step) =>
      routes(step).flatMap((edge, i) => {
        const source = proxy.get(step.id) ?? step.id,
          target = proxy.get(edge.to) ?? edge.to;
        if (source === target && proxy.has(step.id)) return [];
        return [
          {
            id: step.id + ":" + i,
            source,
            target,
            data: { step: step.id },
            label:
              i === (step.next?.length ?? 0)
                ? "At limit"
                : edge.when
                  ? edge.when.exists
                    ? "Exists"
                    : String(JSON.stringify(edge.when.equals)).slice(0, 24)
                  : undefined,
            labelStyle: { fill: "#68ddbb", fontSize: 11 },
            labelBgStyle: { fill: "#121318" },
          },
        ];
      }) ?? [],
  );
  return (
    <div className="ed-stage">
      {!nodes.length ? (
        <strong>Add your first Step</strong>
      ) : (
        <ReactFlow
          nodes={nodes}
          nodeTypes={nodeTypes}
          edges={edges}
          fitView
          fitViewOptions={{ maxZoom: 1.1 }}
          deleteKeyCode={null}
          multiSelectionKeyCode={null}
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
        >
          <Controls showInteractive={false} orientation="horizontal" />
        </ReactFlow>
      )}
    </div>
  );
}
