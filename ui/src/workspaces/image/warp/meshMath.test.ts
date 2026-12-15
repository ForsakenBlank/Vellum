import { describe, expect, it } from "vitest";

import type { Pin } from "../../../bindings/Pin";
import {
  addPin,
  densityFactor,
  home,
  meshGrid,
  meshLines,
  meshSpacing,
  movePin,
  originalOf,
  pinAt,
  puppetPoint,
  removePin,
  warpArea,
} from "./meshMath";

const still: Pin = { from: [0, 0], to: [0, 0] };
const moved: Pin = { from: [100, 0], to: [100, 40] };

describe("puppet point", () => {
  it("leaves a layer with no pins alone", () => {
    expect(puppetPoint([], [12, 34])).toEqual([12, 34]);
  });

  it("one pin moves the whole layer", () => {
    const pin: Pin = { from: [10, 10], to: [15, 4] };
    expect(puppetPoint([pin], [50, 60])).toEqual([55, 54]);
  });

  it("holds every pin where it was dragged to", () => {
    expect(puppetPoint([still, moved], [0, 0])).toEqual([0, 0]);
    expect(puppetPoint([still, moved], [100, 0])).toEqual([100, 40]);
  });

  it("bends between pins", () => {
    const mid = puppetPoint([still, moved], [50, 0]);
    expect(mid[1]).toBeGreaterThan(5);
    expect(mid[1]).toBeLessThan(35);
  });

  it("moving every pin the same way is a plain shift", () => {
    const both: Pin[] = [
      { from: [0, 0], to: [5, 5] },
      { from: [10, 0], to: [15, 5] },
    ];
    const p = puppetPoint(both, [3, 7]);
    expect(p[0]).toBeCloseTo(8, 3);
    expect(p[1]).toBeCloseTo(12, 3);
  });

  it("blends from rubbery to stiff with the rigidity", () => {
    // a bar with one end dragged up: a stiff layer turns about its other end and keeps
    // its length, a rubbery one just follows the pull
    const bar: Pin[] = [
      { from: [0, 0], to: [0, 0] },
      { from: [100, 0], to: [100, -50] },
    ];
    const v: [number, number] = [25, 30];
    const stiff = puppetPoint(bar, v, 1);
    const rubber = puppetPoint(bar, v, 0);
    const half = puppetPoint(bar, v, 0.5);
    expect(Math.hypot(stiff[0] - rubber[0], stiff[1] - rubber[1])).toBeGreaterThan(1);
    expect(half[0]).toBeCloseTo((stiff[0] + rubber[0]) / 2, 3);
    expect(half[1]).toBeCloseTo((stiff[1] + rubber[1]) / 2, 3);
    expect(puppetPoint(bar, v)).toEqual(stiff);
  });

  it("a rubbery layer still holds its pins", () => {
    const bar: Pin[] = [
      { from: [0, 0], to: [0, 0] },
      { from: [100, 0], to: [100, -50] },
    ];
    expect(puppetPoint(bar, [100, 0], 0)).toEqual([100, -50]);
    expect(puppetPoint(bar, [0, 0], 0)).toEqual([0, 0]);
    expect(puppetPoint(bar, [50, 0], 0)[1]).toBeCloseTo(-25, 3);
  });
});

describe("pins", () => {
  it("a pin added on the bent picture does not make it jump", () => {
    const pins = [still, moved];
    const at: [number, number] = [60, 20];
    const next = addPin(pins, at);
    expect(next).toHaveLength(3);
    const here = puppetPoint(next, next[2]?.from ?? [0, 0]);
    expect(here[0]).toBeCloseTo(60, 1);
    expect(here[1]).toBeCloseTo(20, 1);
    // and a point far from it barely moves
    const before = puppetPoint(pins, [0, 200]);
    const after = puppetPoint(next, [0, 200]);
    expect(Math.hypot(before[0] - after[0], before[1] - after[1])).toBeLessThan(25);
  });

  it("the first pin starts where it was put", () => {
    expect(addPin([], [30, 40])).toEqual([{ from: [30, 40], to: [30, 40] }]);
  });

  it("finds where a bent point came from", () => {
    const pins = [still, moved];
    const lands = puppetPoint(pins, [70, 10]);
    const back = originalOf(pins, lands);
    expect(back[0]).toBeCloseTo(70, 1);
    expect(back[1]).toBeCloseTo(10, 1);
  });

  it("finds the pin under a point, nearest first", () => {
    const pins: Pin[] = [
      { from: [10, 10], to: [10, 10] },
      { from: [14, 10], to: [14, 10] },
    ];
    expect(pinAt(pins, [13, 10], 9)).toBe(1);
    expect(pinAt(pins, [200, 200], 9)).toBe(-1);
  });

  it("looks for a pin where it was dragged to, not where it started", () => {
    const pins: Pin[] = [{ from: [0, 0], to: [50, 50] }];
    expect(pinAt(pins, [50, 50], 5)).toBe(0);
    expect(pinAt(pins, [0, 0], 5)).toBe(-1);
  });

  it("moves and removes pins without changing the list it was given", () => {
    const pins = [still, moved];
    const dragged = movePin(pins, 1, [120, 70]);
    expect(dragged[1]).toEqual({ from: [100, 0], to: [120, 70] });
    expect(pins[1]).toBe(moved);
    expect(removePin(pins, 0)).toEqual([moved]);
    expect(pins).toHaveLength(2);
  });
});

describe("the mesh", () => {
  const area = { x: 0, y: 0, w: 400, h: 400 };

  it("has the same spacing as the engine", () => {
    expect(meshSpacing({ x: 0, y: 0, w: 100, h: 100 })).toBe(8);
    expect(meshSpacing({ x: 0, y: 0, w: 4000, h: 3000 })).toBe(20);
    expect(meshSpacing({ x: 0, y: 0, w: 40000, h: 3000 })).toBe(64);
    expect(meshSpacing(area, Number.NaN)).toBe(meshSpacing(area));
  });

  it("gets denser with the density option", () => {
    const few = meshGrid(area, meshSpacing(area, densityFactor("fewer")));
    const normal = meshGrid(area, meshSpacing(area, densityFactor("normal")));
    const many = meshGrid(area, meshSpacing(area, densityFactor("more")));
    expect(few.cols).toBeLessThan(normal.cols);
    expect(normal.cols).toBeLessThan(many.cols);
  });

  it("starts at the area's corner and spans at least all of it", () => {
    const grid = meshGrid({ x: 10, y: 20, w: 100, h: 50 }, 16);
    expect(home(grid, 0, 0)).toEqual([10, 20]);
    expect(home(grid, grid.cols - 1, grid.rows - 1)[0]).toBeGreaterThanOrEqual(110);
  });

  it("covers the layer and the canvas", () => {
    expect(warpArea({ x: -20, y: 5, w: 100, h: 50 }, { width: 200, height: 100 })).toEqual({
      x: -20,
      y: 0,
      w: 220,
      h: 100,
    });
    expect(warpArea({ x: 0, y: 0, w: 0, h: 0 }, { width: 200, height: 100 })).toEqual({
      x: 0,
      y: 0,
      w: 200,
      h: 100,
    });
  });

  it("draws straight lines until a pin bends them", () => {
    const flat = meshLines(area, 1, [], 1);
    expect(flat.length).toBeGreaterThan(10);
    for (const line of flat) {
      const xs = new Set(line.map((p) => Math.round(p[0])));
      const ys = new Set(line.map((p) => Math.round(p[1])));
      expect(xs.size === 1 || ys.size === 1).toBe(true);
    }
    const bent = meshLines(area, 1, [still, { from: [400, 0], to: [400, 80] }], 1);
    const crooked = bent.some((line) => {
      const ys = new Set(line.map((p) => Math.round(p[1])));
      const xs = new Set(line.map((p) => Math.round(p[0])));
      return ys.size > 1 && xs.size > 1;
    });
    expect(crooked).toBe(true);
  });

  it("keeps the number of lines small on a huge layer", () => {
    const lines = meshLines({ x: 0, y: 0, w: 20000, h: 20000 }, 2, [], 1);
    expect(lines.length).toBeLessThan(90);
    const points = lines.reduce((n, l) => n + l.length, 0);
    expect(points).toBeLessThan(20000);
  });
});
