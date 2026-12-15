import type { StrokePoint } from "../../bindings/StrokePoint";
import type { ImageState } from "../../bindings/ImageState";
import type { ViewportApi, ViewportContext } from "../../components/viewport/tool";
import { ipc } from "../../lib/ipc";
import type { Snapper } from "./aids";
import type { ToolState } from "./store";

// what every image tool shares: the environment the window gives it and a few small
// helpers for talking to the engine and drawing on the overlay

export type Pt = [number, number];

export interface ToolEnv {
  doc: string;
  state: ImageState | null;
  tools: ToolState;
  /** the viewport's zoom commands, once it is ready */
  view: ViewportApi | null;
  /** says what went wrong in a toast */
  fail: (err: unknown) => void;
  pickColor: (rgb: [number, number, number], background: boolean) => void;
  /** lines drags up with guides, the grid, the canvas and other layers */
  snap: Snapper;
}

export const ACCENT = "#ffb547";

/** runs `task` with the newest value, never more than one at a time */
export function latest<T>(task: (value: T) => Promise<unknown>) {
  let busy = false;
  let next: { value: T } | null = null;
  const pump = () => {
    if (busy || !next) return;
    const { value } = next;
    next = null;
    busy = true;
    void task(value).finally(() => {
      busy = false;
      pump();
    });
  };
  return (value: T) => {
    next = { value };
    pump();
  };
}

export function circle(g: CanvasRenderingContext2D, cx: ViewportContext, at: Pt, radius: number) {
  const [x, y] = cx.toView(at[0], at[1]);
  const r = radius * cx.camera().zoom;
  const d = cx.dpr();
  if (r < 3 * d) {
    // too small to read as a circle, show a cross instead
    g.beginPath();
    g.moveTo(x - 5 * d, y);
    g.lineTo(x + 5 * d, y);
    g.moveTo(x, y - 5 * d);
    g.lineTo(x, y + 5 * d);
  } else {
    g.beginPath();
    g.arc(x, y, r, 0, Math.PI * 2);
  }
  g.lineWidth = d;
  g.strokeStyle = "rgba(0,0,0,0.7)";
  g.stroke();
  g.lineWidth = d * 0.6;
  g.strokeStyle = "rgba(255,255,255,0.9)";
  g.stroke();
}

export function run(env: ToolEnv, kind: string, params: unknown) {
  ipc.imageCommand(env.doc, kind, params).catch(env.fail);
}

export function point(event: PointerEvent, cx: ViewportContext): StrokePoint {
  const [x, y] = cx.toDoc(event.clientX, event.clientY);
  // a mouse reports half pressure while pressed; it paints at full strength like photoshop
  const pen = event.pointerType === "pen" || event.pointerType === "touch";
  return {
    x,
    y,
    pressure: pen ? (event.pressure > 0 ? event.pressure : 0.5) : 1,
    tiltX: event.tiltX,
    tiltY: event.tiltY,
  };
}

/** traces points on the overlay, in document pixels */
export function strokePath(
  g: CanvasRenderingContext2D,
  cx: ViewportContext,
  pts: readonly Pt[],
  close: boolean,
) {
  g.beginPath();
  pts.forEach((p, i) => {
    const [x, y] = cx.toView(p[0], p[1]);
    if (i === 0) g.moveTo(x, y);
    else g.lineTo(x, y);
  });
  if (close) g.closePath();
}

/** a line that shows on any picture: dark under, light dashes over */
export function antsLine(g: CanvasRenderingContext2D, cx: ViewportContext, offset: number) {
  const d = cx.dpr();
  g.lineWidth = d;
  g.setLineDash([]);
  g.strokeStyle = "rgba(255,255,255,0.95)";
  g.stroke();
  g.setLineDash([4 * d, 4 * d]);
  g.lineDashOffset = -offset * d;
  g.strokeStyle = "rgba(0,0,0,0.95)";
  g.stroke();
  g.setLineDash([]);
}

/** marching ants for the selection outline, in document pixels */
export function drawAnts(
  g: CanvasRenderingContext2D,
  cx: ViewportContext,
  loops: readonly (readonly Pt[])[],
  time: number,
): boolean {
  if (loops.length === 0) return false;
  const offset = (time / 60) % 8;
  for (const loop of loops) {
    strokePath(g, cx, loop, true);
    antsLine(g, cx, offset);
  }
  return true;
}
