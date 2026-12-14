import { describe, expect, it } from "vitest";

import {
  type CurvePoint,
  MIN_GAP,
  addPoint,
  cleanCurve,
  curvePath,
  evaluate,
  fromLevel,
  hitTest,
  histogramHeights,
  histogramPath,
  identityCurve,
  isIdentity,
  movePoint,
  removePoint,
  sampleCurve,
  toLevel,
} from "./curveMath";

describe("curve evaluation", () => {
  it("is the identity for the default curve", () => {
    expect(isIdentity(identityCurve())).toBe(true);
    for (const x of [0, 0.2, 0.5, 1]) expect(evaluate(identityCurve(), x)).toBeCloseTo(x, 6);
  });

  it("passes through every point it is given", () => {
    const pts: CurvePoint[] = [
      [0, 0],
      [0.25, 0.4],
      [0.6, 0.55],
      [1, 1],
    ];
    for (const [x, y] of pts) expect(evaluate(pts, x)).toBeCloseTo(y, 5);
  });

  // values worked out by hand from the natural cubic spline through (0,0) (0.5,0.7) (1,1),
  // the same spline the engine bakes into its tone tables
  it("matches the engine's natural spline", () => {
    const pts: CurvePoint[] = [
      [0, 0],
      [0.5, 0.7],
      [1, 1],
    ];
    // with equal spans of 0.5 and zero curvature at both ends, the middle point's second
    // derivative solves (h / 3) * m = slope right - slope left
    const m = 3 * ((1 - 0.7) / 0.5 - 0.7 / 0.5);
    const at = (x: number) => {
      const [x0, y0, x1, y1, m0, m1] = x <= 0.5 ? [0, 0, 0.5, 0.7, 0, m] : [0.5, 0.7, 1, 1, m, 0];
      const h = x1 - x0;
      const a = (x1 - x) / h;
      const b = (x - x0) / h;
      return a * y0 + b * y1 + (((a ** 3 - a) * m0 + (b ** 3 - b) * m1) * h * h) / 6;
    };
    for (const x of [0.1, 0.3, 0.5, 0.75, 0.9]) expect(evaluate(pts, x)).toBeCloseTo(at(x), 5);
  });

  it("stays flat outside the first and last points and inside 0 to 1", () => {
    const pts: CurvePoint[] = [
      [0.2, 0.1],
      [0.8, 0.9],
    ];
    expect(evaluate(pts, 0)).toBe(0.1);
    expect(evaluate(pts, 1)).toBe(0.9);
    const steep: CurvePoint[] = [
      [0, 0],
      [0.45, 0.05],
      [0.55, 0.95],
      [1, 1],
    ];
    for (const y of sampleCurve(steep, 64)) {
      expect(y).toBeGreaterThanOrEqual(0);
      expect(y).toBeLessThanOrEqual(1);
    }
  });

  it("samples evenly and draws a path from corner to corner", () => {
    const s = sampleCurve(identityCurve(), 5);
    expect(s).toEqual(
      [0, 0.25, 0.5, 0.75, 1].map((v) => expect.closeTo(v, 6) as unknown as number),
    );
    const path = curvePath(identityCurve(), 100, 4);
    expect(path.startsWith("M0.00 100.00")).toBe(true);
    expect(path.endsWith("L100.00 0.00")).toBe(true);
  });
});

describe("editing points", () => {
  const pts: CurvePoint[] = [
    [0, 0],
    [0.5, 0.5],
    [1, 1],
  ];

  it("adds a point in order and selects it", () => {
    const { points, index } = addPoint(identityCurve(), 0.3, 0.6);
    expect(points).toEqual([
      [0, 0],
      [0.3, 0.6],
      [1, 1],
    ]);
    expect(index).toBe(1);
  });

  it("selects the point already at that spot instead of doubling it", () => {
    const { points, index } = addPoint(pts, 0.5 + MIN_GAP / 2, 0.9);
    expect(points).toHaveLength(3);
    expect(index).toBe(1);
  });

  it("moves a point but never past its neighbours or out of the square", () => {
    expect(movePoint(pts, 1, 0.7, 0.3).points[1]).toEqual([0.7, 0.3]);
    const pastRight = movePoint(pts, 1, 2, 2).points[1];
    expect(pastRight?.[0]).toBeCloseTo(1 - MIN_GAP, 6);
    expect(pastRight?.[1]).toBe(1);
    expect(movePoint(pts, 1, -3, -3).points[1]?.[0]).toBeCloseTo(MIN_GAP, 6);
    // the end points can slide along the edge too, up to their neighbour
    expect(movePoint(pts, 0, 0.2, 0.1).points[0]).toEqual([0.2, 0.1]);
    expect(movePoint(pts, 2, 0.1, 0.9).points[2]?.[0]).toBeCloseTo(0.5 + MIN_GAP, 6);
  });

  it("does not change the list it was given", () => {
    const before = JSON.stringify(pts);
    movePoint(pts, 1, 0.9, 0.9);
    addPoint(pts, 0.2, 0.2);
    removePoint(pts, 1);
    expect(JSON.stringify(pts)).toBe(before);
  });

  it("removes a point but keeps at least two", () => {
    expect(removePoint(pts, 1).points).toEqual(identityCurve());
    expect(removePoint(identityCurve(), 0).points).toEqual(identityCurve());
  });

  it("finds the point under the pointer", () => {
    expect(hitTest(pts, 0.52, 0.49, 0.05)).toBe(1);
    expect(hitTest(pts, 0.7, 0.2, 0.05)).toBe(-1);
    // the nearest wins when two are in reach
    const close: CurvePoint[] = [
      [0.4, 0.4],
      [0.45, 0.45],
    ];
    expect(hitTest(close, 0.44, 0.44, 0.1)).toBe(1);
  });

  it("cleans a curve the way the engine does", () => {
    expect(
      cleanCurve([
        [1.2, 0.5],
        [0.5, -1],
        [0.5, 0.2],
        [Number.NaN, 0],
      ]),
    ).toEqual([
      [0.5, 0],
      [1, 0.5],
    ]);
    expect(cleanCurve([[0.3, 0.3]])).toEqual(identityCurve());
  });

  it("converts between values and the 0 to 255 numbers in the fields", () => {
    expect(toLevel(0.5)).toBe(128);
    expect(toLevel(2)).toBe(255);
    expect(fromLevel(255)).toBe(1);
    expect(toLevel(fromLevel(77))).toBe(77);
  });
});

describe("histograms", () => {
  it("scales bars to the tallest, holding a lone spike back", () => {
    const counts = Array.from({ length: 256 }, (_, i) => (i === 255 ? 1_000_000 : 100));
    const h = histogramHeights(counts);
    expect(h[0]).toBeGreaterThan(0.5);
    expect(h[255]).toBe(1);
    expect(Math.max(...h)).toBe(1);
  });
  it("is flat for an empty histogram", () => {
    expect(histogramHeights([0, 0, 0])).toEqual([0, 0, 0]);
  });
  it("draws a closed path along the bottom", () => {
    const path = histogramPath([1, 2, 4, 2], 40, 20);
    expect(path.startsWith("M0 20")).toBe(true);
    expect(path.endsWith("L40 20 Z")).toBe(true);
    expect(histogramPath([], 40, 20)).toBe("");
  });
});
