// the maths behind the curves editor. a curve is a list of points with x and y from 0 to 1,
// sorted by x. the spline matches the engine's (vellum-gpu nodes/adjust.rs), so the line
// the editor draws is the line the picture gets.

export type CurvePoint = [number, number];

/** the closest two points may be, in value units: one step of an 8 bit channel */
export const MIN_GAP = 1 / 255;

export const identityCurve = (): CurvePoint[] => [
  [0, 0],
  [1, 1],
];

export function isIdentity(points: readonly CurvePoint[]): boolean {
  return (
    points.length === 2 &&
    points[0]?.[0] === 0 &&
    points[0][1] === 0 &&
    points[1]?.[0] === 1 &&
    points[1][1] === 1
  );
}

const clamp01 = (v: number) => Math.min(1, Math.max(0, v));

/** points inside the square, sorted, with the ones closer than the gap dropped */
export function cleanCurve(points: readonly CurvePoint[]): CurvePoint[] {
  const sorted = points
    .filter((p) => Number.isFinite(p[0]) && Number.isFinite(p[1]))
    .map((p): CurvePoint => [clamp01(p[0]), clamp01(p[1])])
    .sort((a, b) => a[0] - b[0]);
  const out: CurvePoint[] = [];
  for (const p of sorted) {
    const last = out[out.length - 1];
    if (last && p[0] - last[0] < MIN_GAP / 4) continue;
    out.push(p);
  }
  return out.length >= 2 ? out : identityCurve();
}

/** the second derivatives of the natural cubic spline through the points */
function slopes(p: readonly CurvePoint[]): number[] {
  const n = p.length;
  const m = new Array<number>(n).fill(0);
  if (n < 3) return m;
  const u = new Array<number>(n).fill(0);
  const at = (i: number): CurvePoint => p[i] ?? [0, 0];
  for (let i = 1; i < n - 1; i++) {
    const span = Math.max(at(i + 1)[0] - at(i - 1)[0], 1e-6);
    const sig = (at(i)[0] - at(i - 1)[0]) / span;
    const q = sig * (m[i - 1] ?? 0) + 2;
    m[i] = (sig - 1) / q;
    const d =
      (at(i + 1)[1] - at(i)[1]) / Math.max(at(i + 1)[0] - at(i)[0], 1e-6) -
      (at(i)[1] - at(i - 1)[1]) / Math.max(at(i)[0] - at(i - 1)[0], 1e-6);
    u[i] = ((6 * d) / span - sig * (u[i - 1] ?? 0)) / q;
  }
  for (let i = n - 2; i >= 0; i--) m[i] = (m[i] ?? 0) * (m[i + 1] ?? 0) + (u[i] ?? 0);
  return m;
}

/** the curve's output at x. flat before the first point and after the last. */
export function evaluate(points: readonly CurvePoint[], x: number): number {
  const n = points.length;
  const first = points[0];
  const last = points[n - 1];
  if (!first || !last) return x;
  if (n === 1 || x <= first[0]) return first[1];
  if (x >= last[0]) return last[1];
  const m = slopes(points);
  let i = 0;
  while (i + 2 < n && x > (points[i + 1]?.[0] ?? 1)) i++;
  const p0 = points[i] ?? first;
  const p1 = points[i + 1] ?? last;
  const h = Math.max(p1[0] - p0[0], 1e-6);
  const a = (p1[0] - x) / h;
  const b = (x - p0[0]) / h;
  const y =
    a * p0[1] +
    b * p1[1] +
    (((a * a * a - a) * (m[i] ?? 0) + (b * b * b - b) * (m[i + 1] ?? 0)) * h * h) / 6;
  return clamp01(y);
}

/** the curve's outputs at `count` evenly spread inputs from 0 to 1 */
export function sampleCurve(points: readonly CurvePoint[], count: number): number[] {
  const n = Math.max(2, Math.round(count));
  return Array.from({ length: n }, (_, i) => evaluate(points, i / (n - 1)));
}

/** an svg path for the curve in a box, y pointing up. `size` is the box's side. */
export function curvePath(points: readonly CurvePoint[], size: number, steps = 64): string {
  return sampleCurve(points, steps + 1)
    .map((y, i) => {
      const x = (i / steps) * size;
      return `${i === 0 ? "M" : "L"}${x.toFixed(2)} ${((1 - y) * size).toFixed(2)}`;
    })
    .join(" ");
}

export interface Edited {
  points: CurvePoint[];
  /** the point the edit left selected */
  index: number;
}

/** adds a point at x with the given y, or selects the one already there */
export function addPoint(points: readonly CurvePoint[], x: number, y: number): Edited {
  const px = clamp01(x);
  const near = points.findIndex((p) => Math.abs(p[0] - px) < MIN_GAP);
  if (near >= 0) return { points: [...points], index: near };
  const out = [...points, [px, clamp01(y)] as CurvePoint].sort((a, b) => a[0] - b[0]);
  return { points: out, index: out.findIndex((p) => p[0] === px) };
}

/** moves a point. it cannot pass its neighbours, and stays inside the square. */
export function movePoint(
  points: readonly CurvePoint[],
  index: number,
  x: number,
  y: number,
): Edited {
  if (index < 0 || index >= points.length) return { points: [...points], index };
  const lo = index > 0 ? (points[index - 1]?.[0] ?? 0) + MIN_GAP : 0;
  const hi = index < points.length - 1 ? (points[index + 1]?.[0] ?? 1) - MIN_GAP : 1;
  const out = points.map((p): CurvePoint => [p[0], p[1]]);
  out[index] = [Math.min(Math.max(clamp01(x), lo), Math.max(lo, hi)), clamp01(y)];
  return { points: out, index };
}

/** takes a point away. a curve keeps at least two. */
export function removePoint(points: readonly CurvePoint[], index: number): Edited {
  if (points.length <= 2 || index < 0 || index >= points.length) {
    return { points: [...points], index: Math.min(index, points.length - 1) };
  }
  const out = points.filter((_, i) => i !== index);
  return { points: out, index: Math.min(index, out.length - 1) };
}

/** the point nearest to (x, y) within `radius`, in value units. -1 when none is near. */
export function hitTest(
  points: readonly CurvePoint[],
  x: number,
  y: number,
  radius: number,
): number {
  let best = -1;
  let bestDistance = radius;
  points.forEach((p, i) => {
    const d = Math.hypot(p[0] - x, p[1] - y);
    if (d <= bestDistance) {
      best = i;
      bestDistance = d;
    }
  });
  return best;
}

/** a point's input or output as the 0 to 255 number the fields show */
export const toLevel = (v: number) => Math.round(clamp01(v) * 255);
export const fromLevel = (n: number) => clamp01(n / 255);

/** the bars of a histogram as heights from 0 to 1. the tallest bars are held back to the
 * 99.5th percentile, so one spike (pure white, say) does not flatten everything else. */
export function histogramHeights(counts: readonly number[]): number[] {
  const nonzero = counts.filter((c) => c > 0).sort((a, b) => a - b);
  if (nonzero.length === 0) return counts.map(() => 0);
  const cap = Math.max(
    nonzero[Math.min(nonzero.length - 1, Math.floor(nonzero.length * 0.995))] ?? 1,
    1,
  );
  return counts.map((c) => Math.min(1, c / cap));
}

/** a filled svg path for a histogram in a box of `width` by `height`, bars from the bottom */
export function histogramPath(counts: readonly number[], width: number, height: number): string {
  const heights = histogramHeights(counts);
  if (heights.length === 0) return "";
  const step = width / heights.length;
  let path = `M0 ${String(height)}`;
  heights.forEach((h, i) => {
    const y = ((1 - h) * height).toFixed(2);
    path += ` L${(i * step).toFixed(2)} ${y} L${((i + 1) * step).toFixed(2)} ${y}`;
  });
  return `${path} L${String(width)} ${String(height)} Z`;
}
