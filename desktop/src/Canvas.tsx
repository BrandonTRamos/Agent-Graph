import { useState } from "react";
import {
  Controls,
  ReactFlow,
  type Node,
  type Edge,
  type ReactFlowProps,
  type Viewport,
} from "@xyflow/react";
import "@xyflow/react/dist/style.css";

// Edit owns a draft. Live and Replay share a read-only viewport for each Run.
// Keep the transform outside the Workflow so navigation never changes a file.
export function Canvas<N extends Node, E extends Edge>({
  runId,
  ...props
}: ReactFlowProps<N, E> & { runId?: number }) {
  const key = "run-viewport-" + runId;
  const [initial] = useState<Viewport | undefined>(() => {
    if (runId === undefined) return;
    try {
      const v = JSON.parse(localStorage.getItem(key) ?? "null");
      if (v && [v.x, v.y, v.zoom].every(Number.isFinite) && v.zoom > 0)
        return v;
    } catch {
      /* Fit if an old setting is unreadable. */
    }
  });
  const editing = runId === undefined;
  return (
    <ReactFlow<N, E>
      {...props}
      defaultViewport={initial}
      fitView={!initial}
      fitViewOptions={{ maxZoom: editing ? 1.1 : 1, padding: 0.08 }}
      minZoom={0.1}
      nodesDraggable={editing}
      nodesConnectable={editing}
      elementsSelectable={editing}
      nodesFocusable={editing}
      edgesFocusable={editing}
      deleteKeyCode={null}
      multiSelectionKeyCode={null}
      onMoveEnd={(_, viewport) => {
        if (!editing) localStorage.setItem(key, JSON.stringify(viewport));
      }}
    >
      <Controls showInteractive={false} orientation="horizontal" />
    </ReactFlow>
  );
}
