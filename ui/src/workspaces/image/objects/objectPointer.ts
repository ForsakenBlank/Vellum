import type { ViewportContext } from "../../../components/viewport/tool";
import { ipc } from "../../../lib/ipc";
import { type Pt, latest } from "../toolKit";

// the part of a tool that shows what a click would pick: it asks the engine for the object
// under the pointer, one question at a time and always about the newest place, and draws
// the answer over the picture.

export interface ObjectPointer {
  move: (at: Pt, cx: ViewportContext) => void;
  /** stops showing an object, until the pointer moves again */
  clear: (cx: ViewportContext) => void;
  draw: (g: CanvasRenderingContext2D, cx: ViewportContext, rgb: string) => void;
}

export function objectPointer(deps: {
  doc: string;
  layer: number | null;
  /** false while the layer cannot answer */
  ready: () => boolean;
  /** the engine no longer knows the layer */
  forgotten: () => void;
}): ObjectPointer {
  let shown: readonly (readonly Pt[])[] = [];
  let over = false;
  const here = () => over;
  const ask = latest(async ({ at, cx }: { at: Pt; cx: ViewportContext }) => {
    if (deps.layer === null || !here()) return;
    const loops = await ipc.imageObjectOutline(deps.doc, deps.layer, at).catch(() => []);
    if (loops === null) deps.forgotten();
    // the pointer can have left, or clicked, while the answer was on its way
    shown = here() ? (loops ?? []) : [];
    cx.redraw();
  });
  return {
    move: (at, cx) => {
      if (!deps.ready()) return;
      over = true;
      ask({ at, cx });
    },
    clear: (cx) => {
      over = false;
      shown = [];
      cx.redraw();
    },
    draw: (g, cx, rgb) => {
      if (shown.length === 0) return;
      g.beginPath();
      for (const line of shown) {
        line.forEach(([x, y], i) => {
          const [vx, vy] = cx.toView(x, y);
          if (i === 0) g.moveTo(vx, vy);
          else g.lineTo(vx, vy);
        });
        g.closePath();
      }
      const d = cx.dpr();
      // holes run the other way round, so either fill rule leaves them out
      g.fillStyle = `rgba(${rgb}, 0.35)`;
      g.fill("evenodd");
      g.lineJoin = "round";
      g.lineWidth = 3 * d;
      g.strokeStyle = "rgba(0, 0, 0, 0.45)";
      g.stroke();
      g.lineWidth = 1.5 * d;
      g.strokeStyle = `rgba(${rgb}, 1)`;
      g.stroke();
    },
  };
}
