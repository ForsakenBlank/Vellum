import type { SubPath } from "../../../bindings/SubPath";
import type { VectorPath } from "../../../bindings/VectorPath";
import type { ViewportContext } from "../../../components/viewport/tool";
import { ACCENT } from "../toolKit";
import { type Pt, segment, segmentCount } from "./bezier";

// how paths look on the canvas: a thin outline in the accent colour over a dark one so it
// shows on any picture, square anchors (filled when picked), and round handle ends on
// thin lines, like photoshop

/** traces a subpath on the overlay with real curves, in device pixels */
export function traceSub(g: CanvasRenderingContext2D, cx: ViewportContext, sub: SubPath) {
  const first = sub.nodes[0];
  if (!first) return;
  const v = (p: Pt) => cx.toView(p[0], p[1]);
  g.moveTo(...v(first.at));
  for (let i = 0; i < segmentCount(sub); i++) {
    const s = segment(sub, i);
    if (!s) continue;
    g.bezierCurveTo(...v(s[1]), ...v(s[2]), ...v(s[3]));
  }
  if (sub.closed) g.closePath();
}

/** an outline that reads on light and dark pictures */
export function outline(
  g: CanvasRenderingContext2D,
  cx: ViewportContext,
  path: VectorPath,
  opts: { color?: string; faint?: boolean; subs?: ReadonlySet<number> | null } = {},
) {
  const d = cx.dpr();
  g.save();
  path.subpaths.forEach((sub, i) => {
    if (opts.subs && !opts.subs.has(i)) return;
    g.beginPath();
    traceSub(g, cx, sub);
    g.setLineDash([]);
    g.lineWidth = 2.5 * d;
    g.strokeStyle = opts.faint ? "rgba(0,0,0,0.25)" : "rgba(0,0,0,0.55)";
    g.stroke();
    g.lineWidth = 1.2 * d;
    g.strokeStyle = opts.faint ? "rgba(255,255,255,0.5)" : (opts.color ?? ACCENT);
    g.stroke();
  });
  g.restore();
}

/** a square anchor, filled when it is picked */
export function anchor(g: CanvasRenderingContext2D, cx: ViewportContext, p: Pt, picked: boolean) {
  const d = cx.dpr();
  const [x, y] = cx.toView(p[0], p[1]);
  const r = 3.5 * d;
  g.fillStyle = picked ? ACCENT : "#fff";
  g.strokeStyle = "rgba(0,0,0,0.85)";
  g.lineWidth = d;
  g.fillRect(x - r, y - r, r * 2, r * 2);
  g.strokeRect(x - r, y - r, r * 2, r * 2);
}

/** a handle: a thin line from its anchor and a round end */
export function handle(g: CanvasRenderingContext2D, cx: ViewportContext, from: Pt, to: Pt) {
  if (from[0] === to[0] && from[1] === to[1]) return;
  const d = cx.dpr();
  const [ax, ay] = cx.toView(from[0], from[1]);
  const [bx, by] = cx.toView(to[0], to[1]);
  g.beginPath();
  g.moveTo(ax, ay);
  g.lineTo(bx, by);
  g.lineWidth = d;
  g.strokeStyle = ACCENT;
  g.stroke();
  g.beginPath();
  g.arc(bx, by, 3 * d, 0, Math.PI * 2);
  g.fillStyle = "#fff";
  g.fill();
  g.strokeStyle = "rgba(0,0,0,0.85)";
  g.stroke();
}

/** a round handle for live corners and other knobs */
export function knob(g: CanvasRenderingContext2D, cx: ViewportContext, p: Pt, hot: boolean) {
  const d = cx.dpr();
  const [x, y] = cx.toView(p[0], p[1]);
  g.beginPath();
  g.arc(x, y, 4 * d, 0, Math.PI * 2);
  g.fillStyle = hot ? ACCENT : "#fff";
  g.fill();
  g.lineWidth = d;
  g.strokeStyle = "rgba(0,0,0,0.85)";
  g.stroke();
}

/** a path's anchors, with handles on the ones `handlesOn` asks for */
export function anchors(
  g: CanvasRenderingContext2D,
  cx: ViewportContext,
  path: VectorPath,
  picked: (sub: number, node: number) => boolean,
  handlesOn: (sub: number, node: number) => boolean,
) {
  path.subpaths.forEach((sub, si) => {
    sub.nodes.forEach((n, ni) => {
      if (!handlesOn(si, ni)) return;
      handle(g, cx, n.at, n.handleIn);
      handle(g, cx, n.at, n.handleOut);
    });
    sub.nodes.forEach((n, ni) => {
      anchor(g, cx, n.at, picked(si, ni));
    });
  });
}
