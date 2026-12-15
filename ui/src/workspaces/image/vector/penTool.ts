import type { SubPath } from "../../../bindings/SubPath";
import type { VectorPath } from "../../../bindings/VectorPath";
import type { ViewportContext, ViewportTool } from "../../../components/viewport/tool";
import { ACCENT, type Pt, type ToolEnv } from "../toolKit";
import {
  clonePath,
  corner,
  curvatureSub,
  deleteAnchor,
  dist,
  hitNode,
  hitSegment,
  insertAnchor,
  pulledAnchor,
} from "./bezier";
import { anchors, outline } from "./overlay";
import { currentPath, freshPathId, sendPath, targetKey, useVector } from "./pathTarget";
import { snap45 } from "./shapeGeometry";

// the pen (p) and the curvature pen (shift p). the pen: click for a corner, drag to pull
// out curve handles, alt while dragging to move the out handle on its own, click the
// first anchor to close. over the path it adds an anchor on a segment and deletes one
// under the pointer. the curvature pen: click points and the curve runs smoothly through
// them; alt click a point to make it a corner or smooth again. enter or esc ends the path.
// the path goes to whatever the paths panel or the selection tools picked, or a new work
// path.

type Drag =
  | {
      kind: "anchor";
      doc: string;
      sub: number;
      node: number;
      /** the in handle alt froze, if it was pressed during the drag */
      keepIn: Pt | null;
    }
  | { kind: "close"; doc: string; sub: number; keepOut: Pt | null }
  | { kind: "curve"; doc: string; sub: number; node: number }
  | { kind: "click"; doc: string };

let drag: Drag | null = null;
let hover: Pt | null = null;

const subOf = (path: VectorPath, i: number | null): SubPath | undefined =>
  i === null ? undefined : path.subpaths[i];

export function penTool(env: ToolEnv): ViewportTool {
  const curvature = env.tools.penKind === "curvature";
  const session = () => useVector.getState();
  const tolerance = (cx: ViewportContext) => 6 / cx.camera().zoom;

  /** the path being drawn into, and the key the pending edit goes under */
  const working = (): { path: VectorPath; key: string } => {
    const s = session();
    // the pen starts a work path when nothing is picked, or when the pick belongs to
    // another document
    if (s.doc !== env.doc || !s.target) {
      const id = env.state ? freshPathId(env.state) : 1;
      s.pick(env.doc, { kind: "saved", id, work: true });
    }
    const cur = currentPath(env.doc, env.state);
    return { path: cur ? clonePath(cur.path) : { subpaths: [] }, key: targetKey(session().target) };
  };
  /** shows an edit straight away; it is sent when the press ends */
  const show = (path: VectorPath, key: string, cx: ViewportContext) => {
    session().set({ pending: { key, path } });
    cx.redraw();
  };
  const commit = () => {
    const cur = currentPath(env.doc, env.state);
    if (cur && env.state) void sendPath(env.doc, env.state, cur.path, env.fail);
  };
  const curvatureNodes = (sub: SubPath, corners: number[]): SubPath =>
    curvatureSub(
      sub.nodes.map((n) => n.at),
      new Set(corners),
      sub.closed,
      sub.op,
    );

  const down = (event: PointerEvent, cx: ViewportContext): boolean => {
    if (event.button !== 0 || !env.state) return false;
    let p = cx.toDoc(event.clientX, event.clientY);
    const tol = tolerance(cx);
    const { path, key } = working();
    const s = session();
    const open = subOf(path, s.open);
    const openIndex = s.open;

    if (open && openIndex !== null) {
      const first = open.nodes[0];
      const last = open.nodes[open.nodes.length - 1];
      // the first anchor closes the path
      if (first && open.nodes.length >= 2 && dist(first.at, p) <= tol) {
        open.closed = true;
        if (curvature) path.subpaths[openIndex] = curvatureNodes(open, s.corners);
        show(path, key, cx);
        s.set({ open: null, corners: [] });
        drag = { kind: "close", doc: env.doc, sub: openIndex, keepOut: null };
        return true;
      }
      // the last anchor loses its out handle, so the next segment starts sharp
      if (!curvature && last && dist(last.at, p) <= tol) {
        last.handleOut = [...last.at];
        last.smooth = false;
        show(path, key, cx);
        drag = { kind: "click", doc: env.doc };
        return true;
      }
      if (curvature) {
        const at = open.nodes.findIndex((n) => dist(n.at, p) <= tol);
        if (at >= 0) {
          if (event.altKey) {
            const corners = s.corners.includes(at)
              ? s.corners.filter((c) => c !== at)
              : [...s.corners, at];
            s.set({ corners });
            path.subpaths[openIndex] = curvatureNodes(open, corners);
            show(path, key, cx);
            drag = { kind: "click", doc: env.doc };
          } else {
            drag = { kind: "curve", doc: env.doc, sub: openIndex, node: at };
          }
          return true;
        }
      }
      if (event.shiftKey && last) p = snap45(last.at, p);
      open.nodes.push(corner(p));
      if (curvature) {
        const corners = event.altKey ? [...s.corners, open.nodes.length - 1] : s.corners;
        s.set({ corners });
        path.subpaths[openIndex] = curvatureNodes(open, corners);
        drag = { kind: "curve", doc: env.doc, sub: openIndex, node: open.nodes.length - 1 };
      } else {
        drag = {
          kind: "anchor",
          doc: env.doc,
          sub: openIndex,
          node: open.nodes.length - 1,
          keepIn: null,
        };
      }
      show(path, key, cx);
      return true;
    }

    // not drawing: work on the path under the pointer first
    if (env.tools.autoAddDelete && path.subpaths.length > 0) {
      const hit = hitNode(path, p, tol);
      if (hit?.part === "anchor") {
        const sub = path.subpaths[hit.sub];
        const isEnd = sub && !sub.closed && (hit.node === 0 || hit.node === sub.nodes.length - 1);
        if (sub && isEnd) {
          // an end of an open subpath carries on from there
          if (hit.node === 0 && sub.nodes.length > 1) {
            sub.nodes.reverse();
            for (const n of sub.nodes) [n.handleIn, n.handleOut] = [n.handleOut, n.handleIn];
          }
          s.set({ open: hit.sub, corners: [] });
          show(path, key, cx);
          drag = { kind: "click", doc: env.doc };
          return true;
        }
        show(deleteAnchor(path, hit.sub, hit.node), key, cx);
        drag = { kind: "click", doc: env.doc };
        return true;
      }
      const seg = hitSegment(path, p, tol);
      if (seg) {
        show(insertAnchor(path, seg.sub, seg.seg, seg.t), key, cx);
        drag = { kind: "click", doc: env.doc };
        return true;
      }
    }
    // a new subpath
    path.subpaths.push({ nodes: [corner(p)], closed: false, op: "combine" });
    const index = path.subpaths.length - 1;
    s.set({ open: index, corners: [] });
    show(path, key, cx);
    drag = curvature
      ? { kind: "curve", doc: env.doc, sub: index, node: 0 }
      : { kind: "anchor", doc: env.doc, sub: index, node: 0, keepIn: null };
    return true;
  };

  const move = (event: PointerEvent, cx: ViewportContext) => {
    const p = cx.toDoc(event.clientX, event.clientY);
    hover = p;
    const d = drag;
    if (!d || d.doc !== env.doc || d.kind === "click") {
      cx.redraw();
      return;
    }
    const cur = currentPath(env.doc, env.state);
    if (!cur) return;
    const path = clonePath(cur.path);
    const key = targetKey(session().target);
    const sub = path.subpaths[d.sub];
    if (!sub) return;
    if (d.kind === "anchor") {
      const node = sub.nodes[d.node];
      if (!node) return;
      if (event.altKey && !d.keepIn) d.keepIn = [...node.handleIn];
      sub.nodes[d.node] = pulledAnchor(node.at, p, event.altKey ? d.keepIn : null);
    } else if (d.kind === "close") {
      const node = sub.nodes[0];
      if (!node) return;
      // the curve arrives at the first anchor along the drag
      if (event.altKey && !d.keepOut) d.keepOut = [...node.handleOut];
      const mirror: Pt = [2 * node.at[0] - p[0], 2 * node.at[1] - p[1]];
      if (dist(node.at, p) < 1e-6) return;
      sub.nodes[0] = {
        at: node.at,
        handleIn: mirror,
        handleOut: event.altKey && d.keepOut ? d.keepOut : p,
        smooth: !event.altKey,
      };
    } else {
      const node = sub.nodes[d.node];
      if (!node) return;
      node.at = p;
      path.subpaths[d.sub] = curvatureNodes(sub, session().corners);
    }
    show(path, key, cx);
  };

  const finish = () => {
    if (session().open !== null) session().set({ open: null, corners: [] });
  };

  return {
    cursor: "crosshair",
    down,
    move,
    up: () => {
      const d = drag;
      drag = null;
      if (d?.doc === env.doc) commit();
    },
    cancel: () => {
      if (drag?.doc === env.doc) commit();
      drag = null;
    },
    key: (event, cx) => {
      if (event.key === "Enter" || event.key === "Escape") {
        if (session().open === null) return false;
        finish();
        cx.redraw();
        return true;
      }
      return false;
    },
    doubleClick: (event, cx) => {
      // a double click on a curvature point turns it into a corner or back, like photoshop
      if (!curvature) return false;
      const s = session();
      const cur = currentPath(env.doc, env.state);
      const open = cur ? subOf(cur.path, s.open) : undefined;
      if (!cur || !open || s.open === null) return false;
      const p = cx.toDoc(event.clientX, event.clientY);
      const at = open.nodes.findIndex((n) => dist(n.at, p) <= tolerance(cx));
      if (at < 0) return false;
      const corners = s.corners.includes(at)
        ? s.corners.filter((c) => c !== at)
        : [...s.corners, at];
      const path = clonePath(cur.path);
      path.subpaths[s.open] = curvatureNodes(open, corners);
      s.set({ corners });
      show(path, targetKey(s.target), cx);
      commit();
      return true;
    },
    draw: (g, cx) => {
      const cur = currentPath(env.doc, env.state);
      const s = session();
      if (!cur) return false;
      outline(g, cx, cur.path);
      const open = subOf(cur.path, s.open);
      // the rubber band: where the next segment would go
      const last = open?.nodes[open.nodes.length - 1];
      if (last && hover && !drag) {
        const d = cx.dpr();
        const v = (q: Pt) => cx.toView(q[0], q[1]);
        g.beginPath();
        g.moveTo(...v(last.at));
        g.bezierCurveTo(...v(last.handleOut), ...v(hover), ...v(hover));
        g.lineWidth = d;
        g.setLineDash([4 * d, 3 * d]);
        g.strokeStyle = ACCENT;
        g.stroke();
        g.setLineDash([]);
      }
      anchors(
        g,
        cx,
        cur.path,
        (si, ni) => si === s.open && ni === (open?.nodes.length ?? 0) - 1,
        (si, ni) =>
          si === s.open &&
          (ni >= (open?.nodes.length ?? 0) - 2 || (drag?.kind === "close" && ni === 0)),
      );
      return false;
    },
  };
}
