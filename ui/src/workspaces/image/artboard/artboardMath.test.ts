import { describe, expect, it } from "vitest";

import type { LayerState } from "../../../bindings/LayerState";
import {
  artboardAt,
  artboards,
  handleAt,
  handlePoint,
  moveBox,
  resizeBox,
  roundBox,
} from "./artboardMath";

const box = { x: 100, y: 100, w: 200, h: 100 };

function layer(
  id: number,
  rect: { x: number; y: number; w: number; h: number } | null,
  children: LayerState[] = [],
) {
  return {
    id,
    name: `l${String(id)}`,
    children,
    artboard: rect ? { rect, background: null } : null,
  } as unknown as LayerState;
}

describe("handles", () => {
  it("finds the nearest handle within reach and none outside it", () => {
    expect(handleAt(box, [101, 99], 8)).toBe("nw");
    expect(handleAt(box, [200, 101], 8)).toBe("n");
    expect(handleAt(box, [299, 199], 8)).toBe("se");
    expect(handleAt(box, [200, 150], 8)).toBeNull();
  });
  it("places the middle handles on the edges' middles", () => {
    expect(handlePoint(box, "e")).toEqual([300, 150]);
    expect(handlePoint(box, "s")).toEqual([200, 200]);
  });
});

describe("resizing", () => {
  it("keeps the opposite corner fixed", () => {
    expect(resizeBox(box, "se", [350, 260], false)).toEqual({ x: 100, y: 100, w: 250, h: 160 });
    expect(resizeBox(box, "nw", [50, 80], false)).toEqual({ x: 50, y: 80, w: 250, h: 120 });
  });
  it("changes one side with an edge handle", () => {
    expect(resizeBox(box, "e", [400, 999], false)).toEqual({ x: 100, y: 100, w: 300, h: 100 });
    expect(resizeBox(box, "n", [999, 50], false)).toEqual({ x: 100, y: 50, w: 200, h: 150 });
  });
  it("flips instead of turning inside out", () => {
    expect(resizeBox(box, "e", [40, 150], false)).toEqual({ x: 40, y: 100, w: 60, h: 100 });
  });
  it("grows from the centre with alt", () => {
    expect(resizeBox(box, "e", [350, 150], true)).toEqual({ x: 50, y: 100, w: 300, h: 100 });
    expect(resizeBox(box, "se", [350, 250], true)).toEqual({ x: 50, y: 50, w: 300, h: 200 });
  });
});

describe("moving and rounding", () => {
  it("moves by whole pixels and rounds each edge", () => {
    expect(moveBox(box, 10.4, -5.6)).toEqual({ x: 110, y: 94, w: 200, h: 100 });
    expect(roundBox({ x: 0.4, y: 0.6, w: 10.2, h: 10.2 })).toEqual({ x: 0, y: 1, w: 11, h: 10 });
  });
});

describe("finding artboards", () => {
  const list = [
    layer(1, { x: 0, y: 0, w: 100, h: 100 }),
    layer(2, null, [layer(3, { x: 50, y: 50, w: 100, h: 100 })]),
    layer(4, { x: 60, y: 60, w: 10, h: 10 }),
  ];
  it("lists them top first, including inside groups", () => {
    expect(artboards(list).map((l) => l.id)).toEqual([4, 3, 1]);
  });
  it("picks the topmost one under a point", () => {
    expect(artboardAt(list, [65, 65])?.id).toBe(4);
    expect(artboardAt(list, [55, 55])?.id).toBe(3);
    expect(artboardAt(list, [10, 10])?.id).toBe(1);
    expect(artboardAt(list, [500, 500])).toBeNull();
  });
});
