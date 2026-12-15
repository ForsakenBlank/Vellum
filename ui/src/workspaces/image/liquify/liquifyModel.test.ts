import { describe, expect, it } from "vitest";

import {
  LIQUIFY_TOOLS,
  THAW_ALL,
  brushFor,
  defaultLiquify,
  densify,
  holdInterval,
  holdsStill,
  paintsMask,
  stepSize,
  toolForKey,
} from "./liquifyModel";

describe("liquify tools", () => {
  it("has a key for every tool and no key twice", () => {
    const keys = LIQUIFY_TOOLS.map((t) => t.key);
    expect(new Set(keys).size).toBe(keys.length);
    for (const t of LIQUIFY_TOOLS) expect(toolForKey(t.key.toLowerCase())).toBe(t.id);
    expect(toolForKey("W")).toBe("forwardWarp");
    expect(toolForKey("F")).toBe("freeze");
    expect(toolForKey("Q")).toBeNull();
  });

  it("knows which tools keep working when held still", () => {
    expect(holdsStill("pucker")).toBe(true);
    expect(holdsStill("twirl")).toBe(true);
    expect(holdsStill("forwardWarp")).toBe(false);
    expect(holdsStill("freeze")).toBe(false);
    expect(paintsMask("freeze")).toBe(true);
    expect(paintsMask("thaw")).toBe(true);
    expect(paintsMask("bloat")).toBe(false);
  });

  it("thaws everything with one dab", () => {
    expect(THAW_ALL.tool).toBe("thaw");
    expect(THAW_ALL.size).toBeGreaterThan(100000);
  });
});

describe("brush settings", () => {
  it("sends the options as the engine's brush", () => {
    expect(brushFor({ ...defaultLiquify, size: 80, density: 0.3, pressure: 0.6 })).toEqual({
      tool: "forwardWarp",
      size: 80,
      density: 0.3,
      pressure: 0.6,
    });
  });

  it("scales the pressure by the pen when that is on, and only then", () => {
    const o = { ...defaultLiquify, pressure: 0.8 };
    expect(brushFor(o, 0.5).pressure).toBeCloseTo(0.4, 5);
    expect(brushFor({ ...o, penPressure: false }, 0.5).pressure).toBeCloseTo(0.8, 5);
    expect(brushFor(o, 0).pressure).toBeGreaterThan(0);
  });

  it("waits less between held steps at a higher rate", () => {
    expect(holdInterval(1)).toBeLessThan(holdInterval(0.5));
    expect(holdInterval(0.5)).toBeLessThan(holdInterval(0));
    expect(holdInterval(5)).toBe(holdInterval(1));
  });

  it("steps the size up and down within limits", () => {
    expect(stepSize(100, 1)).toBeGreaterThan(100);
    expect(stepSize(100, -1)).toBeLessThan(100);
    expect(stepSize(1, -1)).toBe(1);
    expect(stepSize(2000, 1)).toBe(2000);
  });
});

describe("densify", () => {
  it("fills a long move with steps no further apart than the step", () => {
    const pts = densify([0, 0], [100, 0], 25);
    expect(pts).toHaveLength(4);
    expect(pts[0]).toEqual([25, 0]);
    expect(pts[3]).toEqual([100, 0]);
  });

  it("keeps a short move as one step, and does nothing without a move", () => {
    expect(densify([0, 0], [3, 4], 25)).toEqual([[3, 4]]);
    expect(densify([5, 5], [5, 5], 25)).toEqual([[5, 5]]);
  });
});
