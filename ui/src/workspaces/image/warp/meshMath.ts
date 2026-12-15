import type { IRect } from "../../../bindings/IRect";
import type { Pin } from "../../../bindings/Pin";

// liquify and puppet warp bend a layer with an even grid of points over it. the engine
// owns the grid (crates/vellum-image/src/warp.rs); these are the same sums in the window,
// so a mesh can be drawn over the layer while the engine bends the pixels, and a click
// on the bent picture can be turned back into a spot on the original.

export type Pt = [number, number];

export const DENSITIES = [
  { id: "fewer", label: "Fewer points", factor: 0.5 },
  { id: "normal", label: "Normal", factor: 1 },
  { id: "more", label: "More points", factor: 2 },
] as const;
export type DensityId = (typeof DENSITIES)[number]["id"];

export function densityFactor(id: DensityId): number {
  return DENSITIES.find((d) => d.id === id)?.factor ?? 1;
}

/** the area a warp covers: the layer's pixels and the canvas, whichever reach further */
export function warpArea(layer: IRect, canvas: { width: number; height: number }): IRect {
  if (layer.w <= 0 || layer.h <= 0) return { x: 0, y: 0, w: canvas.width, h: canvas.height };
  const x0 = Math.min(layer.x, 0);
  const y0 = Math.min(layer.y, 0);
  const x1 = Math.max(layer.x + layer.w, canvas.width);
  const y1 = Math.max(layer.y + layer.h, canvas.height);
  return { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
}

/** the engine's grid spacing: coarser for big layers, scaled by the density */
export function meshSpacing(area: IRect, density = 1): number {
  const long = Math.max(area.w, area.h);
  const base = Math.min(64, Math.max(8, long / 200));
  const factor = Number.isFinite(density) ? Math.min(4, Math.max(0.25, density)) : 1;
  return Math.max(4, base / factor);
}

export interface Grid {
  cols: number;
  rows: number;
  /** x, y, width, height the grid spans */
  source: [number, number, number, number];
}

export function meshGrid(area: IRect, step: number): Grid {
  const cols = Math.max(2, Math.ceil(area.w / step) + 1);
  const rows = Math.max(2, Math.ceil(area.h / step) + 1);
  return { cols, rows, source: [area.x, area.y, step * (cols - 1), step * (rows - 1)] };
}

/** where grid point (c, r) starts */
export function home(grid: Grid, c: number, r: number): Pt {
  return [
    grid.source[0] + (grid.source[2] * c) / (grid.cols - 1),
    grid.source[1] + (grid.source[3] * r) / (grid.rows - 1),
  ];
}

function rigidPoint(pins: readonly Pin[], v: Pt): Pt {
  const [first, second] = pins;
  if (!first) return v;
  if (!second) return [v[0] + first.to[0] - first.from[0], v[1] + first.to[1] - first.from[1]];
  const ws: number[] = [];
  for (const p of pins) {
    const d2 = (p.from[0] - v[0]) ** 2 + (p.from[1] - v[1]) ** 2;
    if (d2 < 1e-8) return p.to;
    ws.push(1 / d2);
  }
  const wsum = ws.reduce((a, b) => a + b, 0);
  const ps: Pt = [0, 0];
  const qs: Pt = [0, 0];
  pins.forEach((p, i) => {
    const w = (ws[i] ?? 0) / wsum;
    ps[0] += p.from[0] * w;
    ps[1] += p.from[1] * w;
    qs[0] += p.to[0] * w;
    qs[1] += p.to[1] * w;
  });
  const d: Pt = [v[0] - ps[0], v[1] - ps[1]];
  const fr: Pt = [0, 0];
  pins.forEach((p, i) => {
    const w = ws[i] ?? 0;
    const px = p.from[0] - ps[0];
    const py = p.from[1] - ps[1];
    const qx = p.to[0] - qs[0];
    const qy = p.to[1] - qs[1];
    const a = px * d[0] + py * d[1];
    const b = px * d[1] - py * d[0];
    fr[0] += w * (qx * a - qy * b);
    fr[1] += w * (qx * b + qy * a);
  });
  const len = Math.hypot(fr[0], fr[1]);
  if (len < 1e-12) return [v[0] + qs[0] - ps[0], v[1] + qs[1] - ps[1]];
  const dl = Math.hypot(d[0], d[1]);
  return [(dl * fr[0]) / len + qs[0], (dl * fr[1]) / len + qs[1]];
}

/**
 * where `v` lands when the pins move, the same as the engine's puppet_point_with.
 * rigidity 1 bends like a stiff puppet, 0 stretches like rubber.
 */
export function puppetPoint(pins: readonly Pin[], v: Pt, rigidity = 1): Pt {
  const stiff = Number.isFinite(rigidity) ? Math.min(1, Math.max(0, rigidity)) : 1;
  const rigid = rigidPoint(pins, v);
  if (stiff >= 1 || pins.length < 2) return rigid;
  let total = 0;
  const pull: Pt = [0, 0];
  for (const p of pins) {
    const d2 = (p.from[0] - v[0]) ** 2 + (p.from[1] - v[1]) ** 2;
    if (d2 < 1e-8) return p.to;
    const w = 1 / d2;
    total += w;
    pull[0] += (p.to[0] - p.from[0]) * w;
    pull[1] += (p.to[1] - p.from[1]) * w;
  }
  const soft: Pt = [v[0] + pull[0] / total, v[1] + pull[1] / total];
  return [soft[0] + (rigid[0] - soft[0]) * stiff, soft[1] + (rigid[1] - soft[1]) * stiff];
}

/**
 * the spot on the original picture that the pins have moved to `target`. a pin placed
 * there starts from it, so adding a pin to a bent layer does not make it jump.
 */
export function originalOf(pins: readonly Pin[], target: Pt, rigidity = 1): Pt {
  let at: Pt = [target[0], target[1]];
  for (let i = 0; i < 24; i++) {
    const now = puppetPoint(pins, at, rigidity);
    const err: Pt = [target[0] - now[0], target[1] - now[1]];
    if (Math.hypot(err[0], err[1]) < 0.01) break;
    at = [at[0] + err[0], at[1] + err[1]];
  }
  return at;
}

/** the pin under a point (pins are drawn where they were dragged to), nearest first */
export function pinAt(pins: readonly Pin[], at: Pt, radius: number): number {
  let best = -1;
  let bestDistance = radius;
  pins.forEach((p, i) => {
    const d = Math.hypot(p.to[0] - at[0], p.to[1] - at[1]);
    if (d <= bestDistance) {
      best = i;
      bestDistance = d;
    }
  });
  return best;
}

/** a new pin where the click landed on the bent picture */
export function addPin(pins: readonly Pin[], at: Pt, rigidity = 1): Pin[] {
  return [...pins, { from: originalOf(pins, at, rigidity), to: [at[0], at[1]] }];
}

export function movePin(pins: readonly Pin[], index: number, to: Pt): Pin[] {
  return pins.map((p, i) => (i === index ? { from: p.from, to: [to[0], to[1]] } : p));
}

export function removePin(pins: readonly Pin[], index: number): Pin[] {
  return pins.filter((_, i) => i !== index);
}

/** the mesh as lines to draw: about `lines` rows and columns, each following the bend */
export function meshLines(
  area: IRect,
  density: number,
  pins: readonly Pin[],
  rigidity: number,
  lines = 28,
): Pt[][] {
  const grid = meshGrid(area, meshSpacing(area, density));
  const strideR = Math.max(1, Math.round((grid.rows - 1) / lines));
  const strideC = Math.max(1, Math.round((grid.cols - 1) / lines));
  const place = (c: number, r: number): Pt => puppetPoint(pins, home(grid, c, r), rigidity);
  const out: Pt[][] = [];
  const rowsToDraw = new Set<number>();
  for (let r = 0; r < grid.rows; r += strideR) rowsToDraw.add(r);
  rowsToDraw.add(grid.rows - 1);
  const colsToDraw = new Set<number>();
  for (let c = 0; c < grid.cols; c += strideC) colsToDraw.add(c);
  colsToDraw.add(grid.cols - 1);
  for (const r of rowsToDraw) {
    const row: Pt[] = [];
    for (let c = 0; c < grid.cols; c += Math.max(1, strideC >> 1)) row.push(place(c, r));
    row.push(place(grid.cols - 1, r));
    out.push(row);
  }
  for (const c of colsToDraw) {
    const col: Pt[] = [];
    for (let r = 0; r < grid.rows; r += Math.max(1, strideR >> 1)) col.push(place(c, r));
    col.push(place(c, grid.rows - 1));
    out.push(col);
  }
  return out;
}
