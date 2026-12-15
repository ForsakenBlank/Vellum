import type { PathNode } from "../../../bindings/PathNode";
import type { PathOp } from "../../../bindings/PathOp";
import type { SubPath } from "../../../bindings/SubPath";
import type { VectorPath } from "../../../bindings/VectorPath";

// the maths the pen and selection tools share: points on a cubic curve, the nearest
// point of a path to the pointer, what part of a path the pointer is over, splitting a
// curve to add an anchor, and keeping smooth handles in line. everything is in document
// pixels and works on the engine's own path types, so a result can be sent as it is.

export type Pt = [number, number];

export const lerp = (a: Pt, b: Pt, t: number): Pt => [
  a[0] + (b[0] - a[0]) * t,
  a[1] + (b[1] - a[1]) * t,
];
export const dist = (a: Pt, b: Pt) => Math.hypot(a[0] - b[0], a[1] - b[1]);
const same = (a: Pt, b: Pt) => a[0] === b[0] && a[1] === b[1];

/** a sharp anchor with no handles */
export function corner(p: Pt): PathNode {
  return { at: [p[0], p[1]], handleIn: [p[0], p[1]], handleOut: [p[0], p[1]], smooth: false };
}

/** a point on the cubic p0 p1 p2 p3 at t */
export function cubicAt(p0: Pt, p1: Pt, p2: Pt, p3: Pt, t: number): Pt {
  const u = 1 - t;
  const a = u * u * u;
  const b = 3 * u * u * t;
  const c = 3 * u * t * t;
  const d = t * t * t;
  return [
    a * p0[0] + b * p1[0] + c * p2[0] + d * p3[0],
    a * p0[1] + b * p1[1] + c * p2[1] + d * p3[1],
  ];
}

/** the four control points of the segment that leaves node `i` of a subpath */
export function segment(sub: SubPath, i: number): [Pt, Pt, Pt, Pt] | null {
  const n = sub.nodes.length;
  const last = sub.closed ? n : n - 1;
  if (i < 0 || i >= last) return null;
  const a = sub.nodes[i];
  const b = sub.nodes[(i + 1) % n];
  if (!a || !b) return null;
  return [a.at, a.handleOut, b.handleIn, b.at];
}

export function segmentCount(sub: SubPath): number {
  const n = sub.nodes.length;
  return sub.closed ? n : Math.max(0, n - 1);
}

/** a segment cut into short straight pieces, like the engine draws it */
export function flattenSegment(p0: Pt, p1: Pt, p2: Pt, p3: Pt): Pt[] {
  if (same(p0, p1) && same(p2, p3)) return [p3];
  const rough = dist(p0, p1) + dist(p1, p2) + dist(p2, p3);
  const n = Math.min(256, Math.max(1, Math.ceil(rough / 1.5)));
  const out: Pt[] = [];
  for (let i = 1; i <= n; i++) out.push(cubicAt(p0, p1, p2, p3, i / n));
  return out;
}

/** a subpath as points: the first anchor, then each segment cut into short pieces */
export function flattenSub(sub: SubPath): Pt[] {
  const first = sub.nodes[0];
  if (!first) return [];
  const out: Pt[] = [first.at];
  for (let i = 0; i < segmentCount(sub); i++) {
    const s = segment(sub, i);
    if (s) out.push(...flattenSegment(...s));
  }
  return out;
}

/** the nearest point on a segment to `p`, by sampling then narrowing in on the best t */
export function nearestOnSegment(
  seg: [Pt, Pt, Pt, Pt],
  p: Pt,
): { t: number; at: Pt; dist: number } {
  const steps = 32;
  let bestT = 0;
  let best = Infinity;
  for (let i = 0; i <= steps; i++) {
    const t = i / steps;
    const d = dist(cubicAt(...seg, t), p);
    if (d < best) {
      best = d;
      bestT = t;
    }
  }
  // halve the search window around the best sample until it is tiny
  let span = 1 / steps;
  while (span > 1e-5) {
    const lo = Math.max(0, bestT - span);
    const hi = Math.min(1, bestT + span);
    const dl = dist(cubicAt(...seg, lo), p);
    const dh = dist(cubicAt(...seg, hi), p);
    if (dl < best) {
      best = dl;
      bestT = lo;
    }
    if (dh < best) {
      best = dh;
      bestT = hi;
    }
    span /= 2;
  }
  return { t: bestT, at: cubicAt(...seg, bestT), dist: best };
}

export interface SegmentHit {
  sub: number;
  /** the segment that leaves this node */
  seg: number;
  t: number;
  at: Pt;
  dist: number;
}

/** the segment of a path nearest to `p`, if one is within `tolerance` */
export function hitSegment(path: VectorPath, p: Pt, tolerance: number): SegmentHit | null {
  let best: SegmentHit | null = null;
  path.subpaths.forEach((sub, si) => {
    for (let i = 0; i < segmentCount(sub); i++) {
      const s = segment(sub, i);
      if (!s) continue;
      // skip a segment whose hull is nowhere near, before the costly search
      const xs = s.map((q) => q[0]);
      const ys = s.map((q) => q[1]);
      if (
        p[0] < Math.min(...xs) - tolerance ||
        p[0] > Math.max(...xs) + tolerance ||
        p[1] < Math.min(...ys) - tolerance ||
        p[1] > Math.max(...ys) + tolerance
      ) {
        continue;
      }
      const near = nearestOnSegment(s, p);
      if (near.dist <= tolerance && (!best || near.dist < best.dist)) {
        best = { sub: si, seg: i, ...near };
      }
    }
  });
  return best;
}

export type NodePart = "anchor" | "in" | "out";

export interface NodeHit {
  sub: number;
  node: number;
  part: NodePart;
}

/** the anchor or handle under `p`. handles count only on `withHandles` nodes, the way
 * photoshop shows handles only on the anchors you picked and their neighbours. */
export function hitNode(
  path: VectorPath,
  p: Pt,
  tolerance: number,
  withHandles: (sub: number, node: number) => boolean = () => false,
): NodeHit | null {
  let best: NodeHit | null = null;
  let bestD = Infinity;
  const consider = (hit: NodeHit, q: Pt, bias: number) => {
    const d = dist(q, p);
    if (d <= tolerance && d + bias < bestD) {
      best = hit;
      bestD = d + bias;
    }
  };
  path.subpaths.forEach((sub, si) => {
    sub.nodes.forEach((n, ni) => {
      consider({ sub: si, node: ni, part: "anchor" }, n.at, 0);
      if (!withHandles(si, ni)) return;
      // a handle sitting on its anchor cannot be grabbed apart from it
      if (!same(n.handleIn, n.at)) consider({ sub: si, node: ni, part: "in" }, n.handleIn, 0.01);
      if (!same(n.handleOut, n.at)) consider({ sub: si, node: ni, part: "out" }, n.handleOut, 0.01);
    });
  });
  return best;
}

/** de casteljau: cuts a segment at t into two, giving the new anchor between them */
export function splitCubic(
  p0: Pt,
  p1: Pt,
  p2: Pt,
  p3: Pt,
  t: number,
): { left: [Pt, Pt, Pt, Pt]; right: [Pt, Pt, Pt, Pt] } {
  const a = lerp(p0, p1, t);
  const b = lerp(p1, p2, t);
  const c = lerp(p2, p3, t);
  const d = lerp(a, b, t);
  const e = lerp(b, c, t);
  const m = lerp(d, e, t);
  return { left: [p0, a, d, m], right: [m, e, c, p3] };
}

const clonePath = (path: VectorPath): VectorPath => ({
  subpaths: path.subpaths.map((s) => ({
    ...s,
    nodes: s.nodes.map((n) => ({
      at: [...n.at] as Pt,
      handleIn: [...n.handleIn] as Pt,
      handleOut: [...n.handleOut] as Pt,
      smooth: n.smooth,
    })),
  })),
});

export { clonePath };

/** adds an anchor on a segment without changing the curve's shape */
export function insertAnchor(path: VectorPath, sub: number, seg: number, t: number): VectorPath {
  const out = clonePath(path);
  const s = out.subpaths[sub];
  const cps = s && segment(s, seg);
  if (!s || !cps) return out;
  const n = s.nodes.length;
  const a = s.nodes[seg];
  const b = s.nodes[(seg + 1) % n];
  if (!a || !b) return out;
  const curved = !(same(cps[0], cps[1]) && same(cps[2], cps[3]));
  const { left, right } = splitCubic(...cps, t);
  const node: PathNode = curved
    ? { at: left[3], handleIn: left[2], handleOut: right[1], smooth: true }
    : corner(left[3]);
  if (curved) {
    a.handleOut = left[1];
    b.handleIn = right[2];
  }
  s.nodes.splice(seg + 1, 0, node);
  return out;
}

/** removes an anchor. a subpath left with no anchors stays as an empty one, so subpath
 * numbers still line up with a shape layer's items; [`prunePath`] drops them. */
export function deleteAnchor(path: VectorPath, sub: number, node: number): VectorPath {
  const out = clonePath(path);
  const s = out.subpaths[sub];
  if (!s) return out;
  s.nodes.splice(node, 1);
  if (s.nodes.length < 2) s.closed = false;
  return out;
}

/** a path without its empty subpaths */
export function prunePath(path: VectorPath): VectorPath {
  return { subpaths: path.subpaths.filter((s) => s.nodes.length > 0) };
}

/** the other handle of a smooth anchor, on the far side in line with the one moved.
 * it keeps its own length unless `mirror` is set, when it matches the moved one. */
export function opposite(at: Pt, moved: Pt, other: Pt, mirror: boolean): Pt {
  const dx = moved[0] - at[0];
  const dy = moved[1] - at[1];
  const len = Math.hypot(dx, dy);
  if (len < 1e-9) return [at[0], at[1]];
  const keep = mirror ? len : dist(at, other);
  return [at[0] - (dx / len) * keep, at[1] - (dy / len) * keep];
}

/** moves one handle of an anchor. a smooth anchor turns its other handle to stay in
 * line unless `breakIt` (alt), which makes it a corner with two free handles. */
export function moveHandle(node: PathNode, part: "in" | "out", to: Pt, breakIt: boolean): PathNode {
  const next: PathNode = { ...node, handleIn: [...node.handleIn], handleOut: [...node.handleOut] };
  if (part === "in") next.handleIn = to;
  else next.handleOut = to;
  if (breakIt) {
    next.smooth = false;
    return next;
  }
  if (node.smooth) {
    if (part === "in") next.handleOut = opposite(node.at, to, node.handleOut, false);
    else next.handleIn = opposite(node.at, to, node.handleIn, false);
  }
  return next;
}

/** an anchor dragged out by the pen: the out handle follows the pointer and the in handle
 * mirrors it. with alt the in handle stays where it was, a broken corner. */
export function pulledAnchor(at: Pt, pointer: Pt, keepIn: Pt | null): PathNode {
  if (dist(at, pointer) < 1e-6) return corner(at);
  if (keepIn) return { at, handleIn: keepIn, handleOut: pointer, smooth: false };
  return {
    at,
    handleIn: [2 * at[0] - pointer[0], 2 * at[1] - pointer[1]],
    handleOut: pointer,
    smooth: true,
  };
}

/** moves an anchor and both of its handles */
export function moveAnchor(node: PathNode, dx: number, dy: number): PathNode {
  const shift = (p: Pt): Pt => [p[0] + dx, p[1] + dy];
  return {
    ...node,
    at: shift(node.at),
    handleIn: shift(node.handleIn),
    handleOut: shift(node.handleOut),
  };
}

/** turns a corner into a smooth anchor with handles along its neighbours, or back */
export function toggleSmooth(sub: SubPath, i: number): PathNode | null {
  const node = sub.nodes[i];
  if (!node) return null;
  const hasHandles = !same(node.handleIn, node.at) || !same(node.handleOut, node.at);
  if (hasHandles) return corner(node.at);
  return (
    curvatureNode(
      sub.nodes.map((n) => n.at),
      i,
      sub.closed,
    ) ?? node
  );
}

/** the anchor the curvature pen makes at point `i`: handles along the line between its
 * neighbours, a third of the way to each, so the curve passes smoothly through */
export function curvatureNode(points: Pt[], i: number, closed: boolean): PathNode | null {
  const n = points.length;
  const p = points[i];
  if (!p) return null;
  const prev = closed ? points[(i - 1 + n) % n] : points[i - 1];
  const next = closed ? points[(i + 1) % n] : points[i + 1];
  if (!prev || !next || n < 3) {
    // an end of an open curve: a single handle towards its neighbour
    const other = prev ?? next;
    if (!other || n < 3) return corner(p);
    const toward = lerp(p, other, 1 / 3);
    const nb = points[prev ? i - 2 : i + 2];
    const aim = nb ? lerp(toward, lerp(other, nb, -1 / 6), 0.5) : toward;
    return prev
      ? { at: p, handleIn: aim, handleOut: p, smooth: false }
      : { at: p, handleIn: p, handleOut: aim, smooth: false };
  }
  const dx = next[0] - prev[0];
  const dy = next[1] - prev[1];
  const len = Math.hypot(dx, dy) || 1;
  const ux = dx / len;
  const uy = dy / len;
  const din = dist(p, prev) / 3;
  const dout = dist(p, next) / 3;
  return {
    at: p,
    handleIn: [p[0] - ux * din, p[1] - uy * din],
    handleOut: [p[0] + ux * dout, p[1] + uy * dout],
    smooth: true,
  };
}

/** a curvature pen subpath: smooth anchors get their handles from their neighbours,
 * corners (`corners` holds their indexes) keep none */
export function curvatureSub(
  points: Pt[],
  corners: ReadonlySet<number>,
  closed: boolean,
  op: PathOp = "combine",
): SubPath {
  return {
    nodes: points.map((p, i) =>
      corners.has(i) ? corner(p) : (curvatureNode(points, i, closed) ?? corner(p)),
    ),
    closed,
    op,
  };
}

export function pathBounds(
  path: VectorPath,
): { x: number; y: number; w: number; h: number } | null {
  let x0 = Infinity;
  let y0 = Infinity;
  let x1 = -Infinity;
  let y1 = -Infinity;
  for (const s of path.subpaths) {
    for (const p of flattenSub(s)) {
      x0 = Math.min(x0, p[0]);
      y0 = Math.min(y0, p[1]);
      x1 = Math.max(x1, p[0]);
      y1 = Math.max(y1, p[1]);
    }
  }
  return x0 > x1 ? null : { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
}

/** moves some subpaths of a path (all of them when `subs` is null) */
export function translatePath(
  path: VectorPath,
  dx: number,
  dy: number,
  subs: ReadonlySet<number> | null = null,
): VectorPath {
  return {
    subpaths: path.subpaths.map((s, i) =>
      subs && !subs.has(i) ? s : { ...s, nodes: s.nodes.map((n) => moveAnchor(n, dx, dy)) },
    ),
  };
}

/** true if `p` is inside a closed subpath, by the non zero rule the engine fills with */
export function insideSub(sub: SubPath, p: Pt): boolean {
  const pts = flattenSub(sub);
  if (pts.length < 3) return false;
  let winding = 0;
  for (let i = 0; i < pts.length; i++) {
    const a = pts[i] as Pt;
    const b = pts[(i + 1) % pts.length] as Pt;
    if (a[1] <= p[1] && b[1] > p[1]) {
      if ((b[0] - a[0]) * (p[1] - a[1]) - (p[0] - a[0]) * (b[1] - a[1]) > 0) winding++;
    } else if (b[1] <= p[1] && a[1] > p[1]) {
      if ((b[0] - a[0]) * (p[1] - a[1]) - (p[0] - a[0]) * (b[1] - a[1]) < 0) winding--;
    }
  }
  return winding !== 0;
}

/** the subpath under `p`: on its outline, or inside it when it is closed */
export function hitSub(path: VectorPath, p: Pt, tolerance: number): number | null {
  const edge = hitSegment(path, p, tolerance);
  if (edge) return edge.sub;
  for (let i = path.subpaths.length - 1; i >= 0; i--) {
    const s = path.subpaths[i];
    if (s?.closed && insideSub(s, p)) return i;
  }
  return null;
}

/** two paths that differ only by what a trip through 32 bit floats does to numbers */
export function samePath(a: VectorPath, b: VectorPath, eps = 1e-3): boolean {
  if (a.subpaths.length !== b.subpaths.length) return false;
  const near = (p: Pt, q: Pt) => Math.abs(p[0] - q[0]) <= eps && Math.abs(p[1] - q[1]) <= eps;
  return a.subpaths.every((s, i) => {
    const t = b.subpaths[i];
    if (!t || s.closed !== t.closed || s.op !== t.op || s.nodes.length !== t.nodes.length) {
      return false;
    }
    return s.nodes.every((n, j) => {
      const m = t.nodes[j];
      return (
        m !== undefined &&
        near(n.at, m.at) &&
        near(n.handleIn, m.handleIn) &&
        near(n.handleOut, m.handleOut)
      );
    });
  });
}

/** a path from outline loops, eg the selection's marching ants, with points along nearly
 * straight runs dropped (douglas peucker within `tolerance` pixels) */
export function pathFromLoops(loops: readonly (readonly Pt[])[], tolerance = 1): VectorPath {
  const simplify = (pts: readonly Pt[]): Pt[] => {
    if (pts.length < 3) return [...pts];
    const first = pts[0] as Pt;
    const last = pts[pts.length - 1] as Pt;
    let far = 0;
    let at = 0;
    for (let i = 1; i < pts.length - 1; i++) {
      const p = pts[i] as Pt;
      const d = distToLine(p, first, last);
      if (d > far) {
        far = d;
        at = i;
      }
    }
    if (far <= tolerance) return [first, last];
    const left = simplify(pts.slice(0, at + 1));
    return [...left.slice(0, -1), ...simplify(pts.slice(at))];
  };
  return {
    subpaths: loops
      .filter((l) => l.length >= 3)
      .map((loop) => {
        // split the loop at its far point so the closing run is simplified too
        const start = loop[0] as Pt;
        let far = 0;
        loop.forEach((p, i) => {
          if (dist(p, start) > dist(loop[far] as Pt, start)) far = i;
        });
        const a = simplify(loop.slice(0, far + 1));
        const b = simplify([...loop.slice(far), start]);
        const pts = [...a.slice(0, -1), ...b.slice(0, -1)];
        return { nodes: pts.map(corner), closed: true, op: "combine" };
      }),
  };
}

function distToLine(p: Pt, a: Pt, b: Pt): number {
  const dx = b[0] - a[0];
  const dy = b[1] - a[1];
  const len2 = dx * dx + dy * dy;
  if (len2 === 0) return dist(p, a);
  const t = Math.min(1, Math.max(0, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2));
  return dist(p, [a[0] + t * dx, a[1] + t * dy]);
}
