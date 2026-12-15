import type { ViewportContext } from "../../../components/viewport/tool";
import { ACCENT, type Pt, circle } from "../toolKit";

// what clone stamp and the healing brush draw over the picture: a crosshair where they
// copy from, a footprint the size of the brush round it, and a line from the brush to it.
// the footprint is an outline and a tint, not the copied pixels, since the window has no
// way to read a patch of the picture back.

function crosshair(g: CanvasRenderingContext2D, cx: ViewportContext, at: Pt) {
  const [x, y] = cx.toView(at[0], at[1]);
  const d = cx.dpr();
  const arm = 7 * d;
  g.beginPath();
  g.moveTo(x - arm, y);
  g.lineTo(x + arm, y);
  g.moveTo(x, y - arm);
  g.lineTo(x, y + arm);
  g.lineWidth = 3 * d;
  g.strokeStyle = "rgba(0,0,0,0.75)";
  g.stroke();
  g.lineWidth = d;
  g.strokeStyle = "rgba(255,255,255,0.95)";
  g.stroke();
}

export function drawSource(
  g: CanvasRenderingContext2D,
  cx: ViewportContext,
  options: {
    /** where the brush is, if the pointer is over the picture */
    brush: Pt | null;
    /** where it copies from */
    source: Pt;
    radius: number;
    /** show the footprint and the line, not just the crosshair */
    overlay: boolean;
    /** the source is a point waiting for the first stroke, not following the brush */
    waiting: boolean;
  },
) {
  const { brush, source, radius, overlay, waiting } = options;
  const d = cx.dpr();
  if (overlay) {
    const [sx, sy] = cx.toView(source[0], source[1]);
    const r = Math.max(radius * cx.camera().zoom, 3 * d);
    g.beginPath();
    g.arc(sx, sy, r, 0, Math.PI * 2);
    g.fillStyle = "rgba(255,181,71,0.16)";
    g.fill();
    g.setLineDash([5 * d, 4 * d]);
    g.lineWidth = d;
    g.strokeStyle = ACCENT;
    g.stroke();
    g.setLineDash([]);
    if (brush && !waiting) {
      const [bx, by] = cx.toView(brush[0], brush[1]);
      g.beginPath();
      g.moveTo(bx, by);
      g.lineTo(sx, sy);
      g.lineWidth = d;
      g.setLineDash([2 * d, 4 * d]);
      g.strokeStyle = "rgba(255,255,255,0.6)";
      g.stroke();
      g.setLineDash([]);
    }
  } else {
    circle(g, cx, source, radius);
  }
  crosshair(g, cx, source);
}
