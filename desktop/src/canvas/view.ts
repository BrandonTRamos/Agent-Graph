// Where the canvas opens and how Fit frames it.
import type { Picture } from "./presentation";

export interface View {
  x: number;
  y: number;
  zoom: number;
}

export const MIN_ZOOM = 0.2;
export const MAX_ZOOM = 2.5;
const LEGIBLE = 0.75;

// Open legibly: fit a small graph, but never below 75%. A tall graph opens
// at its top and scrolls; a wide one opens with its start in view.
export function initialView(
  picture: Picture,
  width: number,
  height: number,
): View {
  const b = picture.bounds;
  const fit = Math.min(1.13, (width - 30) / b.width, (height - 124) / b.height);
  if (fit >= LEGIBLE)
    return {
      zoom: fit,
      x: (width - (2 * b.x + b.width) * fit) / 2,
      y: (height - (2 * b.y + b.height) * fit) / 2,
    };
  const zoom = Math.max(LEGIBLE, Math.min(1, (width - 30) / b.width));
  const start = picture.cards.find((c) => c.role === "start");
  let x = (width - (2 * b.x + b.width) * zoom) / 2;
  if (start) {
    // Slide the graph just enough to bring the start pill in.
    const lowest = 15 - start.x * zoom;
    const highest = width - 15 - (start.x + start.width) * zoom;
    x = Math.min(highest, Math.max(lowest, x));
  }
  return { zoom, x, y: 62 - b.y * zoom };
}

export function fitView(picture: Picture, width: number, height: number): View {
  const b = picture.bounds;
  const zoom = Math.max(
    MIN_ZOOM,
    Math.min(1.13, (width - 30) / b.width, (height - 124) / b.height),
  );
  return {
    zoom,
    x: (width - (2 * b.x + b.width) * zoom) / 2,
    y: (height - (2 * b.y + b.height) * zoom) / 2,
  };
}
