import type { LayerState } from "../../../bindings/LayerState";
import type { Box } from "../geometry";

// the artboard tool's maths: which handle a pointer is on, and what a drag does to the box.
// pure, so it is tested without a canvas.

export type Handle = "nw" | "n" | "ne" | "e" | "se" | "s" | "sw" | "w";
export const HANDLES: Handle[] = ["nw", "n", "ne", "e", "se", "s", "sw", "w"];

/** where each handle sits on the box, as fractions of its width and height */
const SPOT: Record<Handle, [number, number]> = {
  nw: [0, 0],
  n: [0.5, 0],
  ne: [1, 0],
  e: [1, 0.5],
  se: [1, 1],
  s: [0.5, 1],
  sw: [0, 1],
  w: [0, 0.5],
};

export function handlePoint(box: Box, handle: Handle): [number, number] {
  const [fx, fy] = SPOT[handle];
  return [box.x + box.w * fx, box.y + box.h * fy];
}

/** the handle within `reach` document pixels of a point, the nearest if several are */
export function handleAt(box: Box, p: [number, number], reach: number): Handle | null {
  let best: Handle | null = null;
  let bestDistance = reach;
  for (const h of HANDLES) {
    const [hx, hy] = handlePoint(box, h);
    const d = Math.hypot(hx - p[0], hy - p[1]);
    if (d <= bestDistance) {
      best = h;
      bestDistance = d;
    }
  }
  return best;
}

export function contains(box: Box, p: [number, number]): boolean {
  return p[0] >= box.x && p[0] < box.x + box.w && p[1] >= box.y && p[1] < box.y + box.h;
}

/** the box a handle drag makes. the opposite edge stays put, and the box never turns
 * inside out: dragging past it flips to the other side. alt resizes from the centre. */
export function resizeBox(
  box: Box,
  handle: Handle,
  to: [number, number],
  fromCentre: boolean,
): Box {
  let left = box.x;
  let right = box.x + box.w;
  let top = box.y;
  let bottom = box.y + box.h;
  const cx = box.x + box.w / 2;
  const cy = box.y + box.h / 2;
  if (handle.includes("w")) left = to[0];
  if (handle.includes("e")) right = to[0];
  if (handle.includes("n")) top = to[1];
  if (handle.includes("s")) bottom = to[1];
  if (fromCentre) {
    if (handle.includes("w")) right = 2 * cx - left;
    if (handle.includes("e")) left = 2 * cx - right;
    if (handle.includes("n")) bottom = 2 * cy - top;
    if (handle.includes("s")) top = 2 * cy - bottom;
  }
  return roundBox({
    x: Math.min(left, right),
    y: Math.min(top, bottom),
    w: Math.abs(right - left),
    h: Math.abs(bottom - top),
  });
}

export function moveBox(box: Box, dx: number, dy: number): Box {
  return roundBox({ ...box, x: box.x + dx, y: box.y + dy });
}

/** whole pixels, like the engine's integer rectangles */
export function roundBox(b: Box): Box {
  const x = Math.round(b.x);
  const y = Math.round(b.y);
  return { x, y, w: Math.round(b.x + b.w) - x, h: Math.round(b.y + b.h) - y };
}

/** every artboard in the layer list, top first, so the one drawn on top is found first */
export function artboards(layers: readonly LayerState[]): LayerState[] {
  const found: LayerState[] = [];
  const walk = (list: readonly LayerState[]) => {
    for (const l of [...list].reverse()) {
      if (l.artboard) found.push(l);
      walk(l.children);
    }
  };
  walk(layers);
  return found;
}

/** the topmost artboard under a point */
export function artboardAt(layers: readonly LayerState[], p: [number, number]): LayerState | null {
  return artboards(layers).find((l) => l.artboard && contains(l.artboard.rect, p)) ?? null;
}
