import type { Geometry } from "../../../bindings/Geometry";
import type { PathNode } from "../../../bindings/PathNode";
import type { PathOp } from "../../../bindings/PathOp";
import type { ShapeLayer } from "../../../bindings/ShapeLayer";
import type { SubPath } from "../../../bindings/SubPath";
import type { VectorPath } from "../../../bindings/VectorPath";
import { type Pt, corner, translatePath } from "./bezier";

// the shape tools' geometry: a twin of the engine's shapes (vector.rs, Geometry::to_path)
// for outlines and hit testing, what a drag with shift and alt makes, moving a shape
// without losing its live corners, and the rectangle's corner handles

const KAPPA = 0.5522848;

/** the built in custom shapes, as the engine names them */
export const CUSTOM_SHAPES = [
  "Heart",
  "Arrow",
  "Speech bubble",
  "Check mark",
  "Lightning",
  "Cross",
] as const;

const closed = (nodes: PathNode[], op: PathOp = "combine"): SubPath => ({
  nodes,
  closed: true,
  op,
});
const polygon = (pts: Pt[]): SubPath => closed(pts.map(corner));

function roundedRect(x: number, y: number, w: number, h: number, radii: number[]): SubPath {
  if (w < 0) [x, w] = [x + w, -w];
  if (h < 0) [y, h] = [y + h, -h];
  const limit = Math.min(w, h) / 2;
  const r = radii.map((v) => Math.min(Math.max(v, 0), limit));
  if (r.every((v) => v <= 0)) {
    return polygon([
      [x, y],
      [x + w, y],
      [x + w, y + h],
      [x, y + h],
    ]);
  }
  const corners: [Pt, Pt, Pt, number][] = [
    [[x, y], [1, 0], [0, 1], r[0] ?? 0],
    [[x + w, y], [0, 1], [-1, 0], r[1] ?? 0],
    [[x + w, y + h], [-1, 0], [0, -1], r[2] ?? 0],
    [[x, y + h], [0, -1], [1, 0], r[3] ?? 0],
  ];
  const nodes: PathNode[] = [];
  for (const [c, out, inn, rr] of corners) {
    if (rr <= 0) {
      nodes.push(corner(c));
      continue;
    }
    const start: Pt = [c[0] + inn[0] * rr, c[1] + inn[1] * rr];
    const end: Pt = [c[0] + out[0] * rr, c[1] + out[1] * rr];
    nodes.push({
      at: start,
      handleIn: start,
      handleOut: [start[0] - inn[0] * rr * KAPPA, start[1] - inn[1] * rr * KAPPA],
      smooth: false,
    });
    nodes.push({
      at: end,
      handleIn: [end[0] - out[0] * rr * KAPPA, end[1] - out[1] * rr * KAPPA],
      handleOut: end,
      smooth: false,
    });
  }
  return closed(nodes);
}

function ellipse(x: number, y: number, w: number, h: number): SubPath {
  const rx = Math.abs(w) / 2;
  const ry = Math.abs(h) / 2;
  const cx = Math.min(x, x + w) + rx;
  const cy = Math.min(y, y + h) + ry;
  const kx = rx * KAPPA;
  const ky = ry * KAPPA;
  return closed([
    {
      at: [cx, cy - ry],
      handleIn: [cx - kx, cy - ry],
      handleOut: [cx + kx, cy - ry],
      smooth: true,
    },
    {
      at: [cx + rx, cy],
      handleIn: [cx + rx, cy - ky],
      handleOut: [cx + rx, cy + ky],
      smooth: true,
    },
    {
      at: [cx, cy + ry],
      handleIn: [cx + kx, cy + ry],
      handleOut: [cx - kx, cy + ry],
      smooth: true,
    },
    {
      at: [cx - rx, cy],
      handleIn: [cx - rx, cy + ky],
      handleOut: [cx - rx, cy - ky],
      smooth: true,
    },
  ]);
}

function custom(name: string, x: number, y: number, w: number, h: number): VectorPath {
  const map = (p: Pt): Pt => [x + p[0] * w, y + p[1] * h];
  const poly = (pts: Pt[]) => polygon(pts.map(map));
  switch (name) {
    case "Heart": {
      const node = (at: Pt, i: Pt, o: Pt): PathNode => ({
        at: map(at),
        handleIn: map(i),
        handleOut: map(o),
        smooth: false,
      });
      return {
        subpaths: [
          closed([
            node([0.5, 0.25], [0.35, 0], [0.65, 0]),
            node([1, 0.3], [1, 0], [1, 0.6]),
            node([0.5, 1], [0.75, 0.8], [0.25, 0.8]),
            node([0, 0.3], [0, 0.6], [0, 0]),
          ]),
        ],
      };
    }
    case "Arrow":
      return {
        subpaths: [
          poly([
            [0, 0.35],
            [0.6, 0.35],
            [0.6, 0.1],
            [1, 0.5],
            [0.6, 0.9],
            [0.6, 0.65],
            [0, 0.65],
          ]),
        ],
      };
    case "Speech bubble": {
      const r = Math.min(w, h) * 0.15;
      return {
        subpaths: [
          roundedRect(x, y, w, h * 0.75, [r, r, r, r]),
          poly([
            [0.2, 0.7],
            [0.45, 0.7],
            [0.15, 1],
          ]),
        ],
      };
    }
    case "Check mark":
      return {
        subpaths: [
          poly([
            [0, 0.55],
            [0.15, 0.4],
            [0.38, 0.62],
            [0.85, 0.1],
            [1, 0.25],
            [0.38, 0.9],
          ]),
        ],
      };
    case "Lightning":
      return {
        subpaths: [
          poly([
            [0.55, 0],
            [0.15, 0.55],
            [0.45, 0.55],
            [0.35, 1],
            [0.85, 0.4],
            [0.55, 0.4],
            [0.7, 0],
          ]),
        ],
      };
    default:
      return {
        subpaths: [
          poly([
            [0.35, 0],
            [0.65, 0],
            [0.65, 0.35],
            [1, 0.35],
            [1, 0.65],
            [0.65, 0.65],
            [0.65, 1],
            [0.35, 1],
            [0.35, 0.65],
            [0, 0.65],
            [0, 0.35],
            [0.35, 0.35],
          ]),
        ],
      };
  }
}

/** a polygon's or star's corner points, the first one straight up when not turned */
export function polygonPoints(
  cx: number,
  cy: number,
  radius: number,
  sides: number,
  star: number,
  rotation: number,
): Pt[] {
  const n = Math.min(100, Math.max(3, Math.round(sides)));
  const inset = Math.min(1, Math.max(0.01, star));
  const count = inset < 1 ? n * 2 : n;
  return Array.from({ length: count }, (_, i) => {
    const a = ((rotation - 90) * Math.PI) / 180 + (Math.PI * 2 * i) / count;
    const r = inset < 1 && i % 2 === 1 ? radius * inset : radius;
    return [cx + Math.cos(a) * r, cy + Math.sin(a) * r] as Pt;
  });
}

/** the path the engine draws for a piece of geometry */
export function geometryPath(g: Geometry): VectorPath {
  switch (g.type) {
    case "rect":
      return { subpaths: [roundedRect(g.x, g.y, g.w, g.h, g.radii)] };
    case "ellipse":
      return { subpaths: [ellipse(g.x, g.y, g.w, g.h)] };
    case "polygon":
      return {
        subpaths: [polygon(polygonPoints(g.cx, g.cy, g.radius, g.sides, g.star, g.rotation))],
      };
    case "line": {
      const dx = g.to[0] - g.from[0];
      const dy = g.to[1] - g.from[1];
      const len = Math.max(Math.hypot(dx, dy), 1e-3);
      const ux = dx / len;
      const uy = dy / len;
      const nx = (-uy * g.weight) / 2;
      const ny = (ux * g.weight) / 2;
      const out: VectorPath = {
        subpaths: [
          polygon([
            [g.from[0] + nx, g.from[1] + ny],
            [g.to[0] + nx, g.to[1] + ny],
            [g.to[0] - nx, g.to[1] - ny],
            [g.from[0] - nx, g.from[1] - ny],
          ]),
        ],
      };
      const head = (tip: Pt, dir: number) => {
        const size = Math.max(g.weight, 1) * 4;
        const back: Pt = [tip[0] - ux * size * dir, tip[1] - uy * size * dir];
        return polygon([
          tip,
          [back[0] + uy * size * 0.5, back[1] - ux * size * 0.5],
          [back[0] - uy * size * 0.5, back[1] + ux * size * 0.5],
        ]);
      };
      if (g.arrow_end) out.subpaths.push(head(g.to, 1));
      if (g.arrow_start) out.subpaths.push(head(g.from, -1));
      return out;
    }
    case "custom":
      return custom(g.name, g.x, g.y, g.w, g.h);
    case "path":
      return g.path;
  }
}

/** a whole shape layer as one path, each item's first subpath carrying its operation,
 * and which item every subpath came from */
export function shapePath(shape: ShapeLayer): { path: VectorPath; items: number[] } {
  const path: VectorPath = { subpaths: [] };
  const items: number[] = [];
  shape.items.forEach((item, i) => {
    geometryPath(item.geometry).subpaths.forEach((s, k) => {
      path.subpaths.push(k === 0 ? { ...s, op: item.op } : s);
      items.push(i);
    });
  });
  return { path, items };
}

/** moves a shape and keeps it live: a rectangle stays a rectangle with its corners */
export function translateGeometry(g: Geometry, dx: number, dy: number): Geometry {
  switch (g.type) {
    case "rect":
    case "ellipse":
    case "custom":
      return { ...g, x: g.x + dx, y: g.y + dy };
    case "polygon":
      return { ...g, cx: g.cx + dx, cy: g.cy + dy };
    case "line":
      return { ...g, from: [g.from[0] + dx, g.from[1] + dy], to: [g.to[0] + dx, g.to[1] + dy] };
    case "path":
      return { type: "path", path: translatePath(g.path, dx, dy) };
  }
}

export type ShapeKind = "rect" | "ellipse" | "polygon" | "line" | "custom";

export interface ShapeDraw {
  kind: ShapeKind;
  /** corner radius for new rectangles */
  radius: number;
  sides: number;
  /** star inset: the inner radius's share of the outer, 1 for a plain polygon */
  star: number;
  weight: number;
  arrowStart: boolean;
  arrowEnd: boolean;
  custom: string;
}

/** the box a drag makes: shift keeps it square, alt grows it from the press out */
export function dragBox(
  start: Pt,
  end: Pt,
  square: boolean,
  fromCentre: boolean,
): { x: number; y: number; w: number; h: number } {
  let dx = end[0] - start[0];
  let dy = end[1] - start[1];
  if (square) {
    const s = Math.max(Math.abs(dx), Math.abs(dy));
    dx = Math.sign(dx || 1) * s;
    dy = Math.sign(dy || 1) * s;
  }
  if (fromCentre) {
    return {
      x: start[0] - Math.abs(dx),
      y: start[1] - Math.abs(dy),
      w: Math.abs(dx) * 2,
      h: Math.abs(dy) * 2,
    };
  }
  return {
    x: Math.min(start[0], start[0] + dx),
    y: Math.min(start[1], start[1] + dy),
    w: Math.abs(dx),
    h: Math.abs(dy),
  };
}

/** a line end snapped to the nearest 45 degrees from its start, like shift does */
export function snap45(start: Pt, end: Pt): Pt {
  const dx = end[0] - start[0];
  const dy = end[1] - start[1];
  const len = Math.hypot(dx, dy);
  const a = Math.round(Math.atan2(dy, dx) / (Math.PI / 4)) * (Math.PI / 4);
  return [start[0] + Math.cos(a) * len, start[1] + Math.sin(a) * len];
}

/** the geometry a shape tool drag makes, or null while it is too small to be a shape */
export function dragGeometry(
  d: ShapeDraw,
  start: Pt,
  end: Pt,
  shift: boolean,
  alt: boolean,
): Geometry | null {
  if (d.kind === "line") {
    const to = shift ? snap45(start, end) : end;
    if (Math.hypot(to[0] - start[0], to[1] - start[1]) < 1) return null;
    const from: Pt = alt ? [2 * start[0] - to[0], 2 * start[1] - to[1]] : start;
    return {
      type: "line",
      from,
      to,
      weight: d.weight,
      arrow_start: d.arrowStart,
      arrow_end: d.arrowEnd,
    };
  }
  if (d.kind === "polygon") {
    // polygons always grow from the press, like photoshop; shift keeps them upright
    const radius = Math.hypot(end[0] - start[0], end[1] - start[1]);
    if (radius < 1) return null;
    const turn = (Math.atan2(end[1] - start[1], end[0] - start[0]) * 180) / Math.PI + 90;
    const step = 360 / Math.max(3, d.sides);
    return {
      type: "polygon",
      cx: start[0],
      cy: start[1],
      radius,
      sides: d.sides,
      star: d.star,
      rotation: shift ? Math.round(turn / step) * step : turn,
    };
  }
  const b = dragBox(start, end, shift, alt);
  if (b.w < 1 || b.h < 1) return null;
  if (d.kind === "rect") {
    const r = d.radius;
    return { type: "rect", ...b, radii: [r, r, r, r] };
  }
  if (d.kind === "ellipse") return { type: "ellipse", ...b };
  return { type: "custom", name: d.custom, ...b };
}

/** where a rectangle's live corner handles sit: inside each corner, along the diagonal
 * by the radius, but never closer to the corner than `inset` so they can be grabbed */
export function cornerHandles(g: Extract<Geometry, { type: "rect" }>, inset: number): Pt[] {
  const x0 = Math.min(g.x, g.x + g.w);
  const y0 = Math.min(g.y, g.y + g.h);
  const w = Math.abs(g.w);
  const h = Math.abs(g.h);
  const limit = Math.min(w, h) / 2;
  const corners: [Pt, Pt][] = [
    [
      [x0, y0],
      [1, 1],
    ],
    [
      [x0 + w, y0],
      [-1, 1],
    ],
    [
      [x0 + w, y0 + h],
      [-1, -1],
    ],
    [
      [x0, y0 + h],
      [1, -1],
    ],
  ];
  return corners.map(([c, dir], i) => {
    const r = Math.min(Math.max(g.radii[i] ?? 0, 0), limit);
    const d = Math.min(Math.max(r, inset), limit);
    return [c[0] + dir[0] * d, c[1] + dir[1] * d] as Pt;
  });
}

/** the radius a corner handle dragged to `p` asks for: how far in along the diagonal */
export function radiusFromHandle(
  g: Extract<Geometry, { type: "rect" }>,
  corner: number,
  p: Pt,
): number {
  const x0 = Math.min(g.x, g.x + g.w);
  const y0 = Math.min(g.y, g.y + g.h);
  const w = Math.abs(g.w);
  const h = Math.abs(g.h);
  const c: Pt[] = [
    [x0, y0],
    [x0 + w, y0],
    [x0 + w, y0 + h],
    [x0, y0 + h],
  ];
  const dirs: Pt[] = [
    [1, 1],
    [-1, 1],
    [-1, -1],
    [1, -1],
  ];
  const at = c[corner] ?? c[0] ?? [0, 0];
  const dir = dirs[corner] ?? [1, 1];
  // the handle moves along the diagonal, so take the average of the two offsets
  const along = ((p[0] - at[0]) * dir[0] + (p[1] - at[1]) * dir[1]) / 2;
  return Math.round(Math.min(Math.max(along, 0), Math.min(w, h) / 2) * 100) / 100;
}
