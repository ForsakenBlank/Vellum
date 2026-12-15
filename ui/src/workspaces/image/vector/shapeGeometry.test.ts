import { describe, expect, it } from "vitest";

import type { Geometry } from "../../../bindings/Geometry";
import { flattenSub } from "./bezier";
import {
  CUSTOM_SHAPES,
  type ShapeDraw,
  cornerHandles,
  dragBox,
  dragGeometry,
  geometryPath,
  radiusFromHandle,
  shapePath,
  snap45,
  translateGeometry,
} from "./shapeGeometry";

const draw: ShapeDraw = {
  kind: "rect",
  radius: 0,
  sides: 5,
  star: 1,
  weight: 4,
  arrowStart: false,
  arrowEnd: true,
  custom: "Heart",
};

describe("shape drags", () => {
  it("makes boxes, squares and boxes from the middle", () => {
    expect(dragBox([10, 10], [40, 30], false, false)).toEqual({ x: 10, y: 10, w: 30, h: 20 });
    expect(dragBox([40, 30], [10, 10], false, false)).toEqual({ x: 10, y: 10, w: 30, h: 20 });
    expect(dragBox([10, 10], [40, 30], true, false)).toEqual({ x: 10, y: 10, w: 30, h: 30 });
    expect(dragBox([10, 10], [40, 30], false, true)).toEqual({ x: -20, y: -10, w: 60, h: 40 });
    expect(dragBox([10, 10], [0, 30], true, true)).toEqual({ x: -10, y: -10, w: 40, h: 40 });
  });

  it("makes each kind of shape", () => {
    expect(dragGeometry({ ...draw, radius: 6 }, [0, 0], [20, 10], false, false)).toEqual({
      type: "rect",
      x: 0,
      y: 0,
      w: 20,
      h: 10,
      radii: [6, 6, 6, 6],
    });
    expect(dragGeometry({ ...draw, kind: "ellipse" }, [0, 0], [20, 10], true, false)).toMatchObject(
      {
        type: "ellipse",
        w: 20,
        h: 20,
      },
    );
    const line = dragGeometry({ ...draw, kind: "line" }, [0, 0], [100, 8], true, false);
    expect(line).toMatchObject({ type: "line", from: [0, 0], arrow_end: true, weight: 4 });
    if (line?.type === "line") expect(line.to[1]).toBeCloseTo(0);
    const star = dragGeometry(
      { ...draw, kind: "polygon", star: 0.5 },
      [50, 50],
      [50, 10],
      false,
      false,
    );
    expect(star).toMatchObject({ type: "polygon", cx: 50, cy: 50, radius: 40, star: 0.5 });
    if (star?.type === "polygon") expect(star.rotation).toBeCloseTo(0);
    expect(dragGeometry(draw, [0, 0], [0.5, 0.5], false, false)).toBeNull();
  });

  it("snaps lines to 45 degrees", () => {
    const p = snap45([0, 0], [10, 9]);
    expect(p[0]).toBeCloseTo(p[1]);
  });
});

describe("shape paths", () => {
  it("draws the same outlines as the engine", () => {
    const rect = geometryPath({ type: "rect", x: 0, y: 0, w: 100, h: 50, radii: [10, 0, 0, 0] });
    // a rounded corner has two anchors, the others one each
    expect(rect.subpaths[0]?.nodes).toHaveLength(5);
    const ellipse = geometryPath({ type: "ellipse", x: 0, y: 0, w: 100, h: 100 });
    for (const p of flattenSub(ellipse.subpaths[0] as never)) {
      expect(Math.hypot(p[0] - 50, p[1] - 50)).toBeCloseTo(50, 0);
    }
    const star = geometryPath({
      type: "polygon",
      cx: 0,
      cy: 0,
      radius: 10,
      sides: 5,
      star: 0.5,
      rotation: 0,
    });
    expect(star.subpaths[0]?.nodes).toHaveLength(10);
    expect(star.subpaths[0]?.nodes[0]?.at[1]).toBeCloseTo(-10);
    const arrows = geometryPath({
      type: "line",
      from: [0, 0],
      to: [10, 0],
      weight: 2,
      arrow_start: true,
      arrow_end: true,
    });
    expect(arrows.subpaths).toHaveLength(3);
    for (const name of CUSTOM_SHAPES) {
      const p = geometryPath({ type: "custom", name, x: 0, y: 0, w: 50, h: 50 });
      expect(p.subpaths.length).toBeGreaterThan(0);
    }
  });

  it("keeps track of which item each subpath came from", () => {
    const { path, items } = shapePath({
      items: [
        {
          geometry: { type: "rect", x: 0, y: 0, w: 10, h: 10, radii: [0, 0, 0, 0] },
          op: "combine",
        },
        {
          geometry: { type: "custom", name: "Speech bubble", x: 0, y: 0, w: 10, h: 10 },
          op: "subtract",
        },
      ],
      fill: [0, 0, 0, 1],
      stroke: null,
    });
    expect(items).toEqual([0, 1, 1]);
    expect(path.subpaths.map((s) => s.op)).toEqual(["combine", "subtract", "combine"]);
  });

  it("moves shapes without losing their live settings", () => {
    const rect: Geometry = { type: "rect", x: 0, y: 0, w: 10, h: 10, radii: [2, 2, 2, 2] };
    expect(translateGeometry(rect, 5, 6)).toEqual({ ...rect, x: 5, y: 6 });
    const line = translateGeometry(
      { type: "line", from: [0, 0], to: [1, 1], weight: 1, arrow_start: false, arrow_end: false },
      1,
      1,
    );
    expect(line).toMatchObject({ from: [1, 1], to: [2, 2] });
  });
});

describe("live corners", () => {
  const rect = {
    type: "rect" as const,
    x: 0,
    y: 0,
    w: 100,
    h: 60,
    radii: [0, 10, 40, 0] as [number, number, number, number],
  };

  it("puts handles inside the corners, never closer than the inset", () => {
    const h = cornerHandles(rect, 5);
    expect(h[0]).toEqual([5, 5]);
    expect(h[1]).toEqual([90, 10]);
    // a radius past half the short side is shown where it is drawn, at 30
    expect(h[2]).toEqual([70, 30]);
    expect(h[3]).toEqual([5, 55]);
  });

  it("reads a radius back from a dragged handle", () => {
    expect(radiusFromHandle(rect, 0, [12, 12])).toBe(12);
    expect(radiusFromHandle(rect, 2, [80, 40])).toBe(20);
    // dragged outside the shape it is a sharp corner, and it cannot pass the middle
    expect(radiusFromHandle(rect, 0, [-5, -5])).toBe(0);
    expect(radiusFromHandle(rect, 0, [90, 90])).toBe(30);
  });
});
