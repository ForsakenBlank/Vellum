import { describe, expect, it } from "vitest";

import type { ImageState } from "../../../bindings/ImageState";
import type { ShapeLayer } from "../../../bindings/ShapeLayer";
import { corner, deleteAnchor, translatePath } from "./bezier";
import { commandFor, freshPathId, shapeFromPath } from "./pathTarget";
import { shapePath } from "./shapeGeometry";

const shape: ShapeLayer = {
  items: [
    { geometry: { type: "rect", x: 0, y: 0, w: 40, h: 20, radii: [4, 4, 4, 4] }, op: "combine" },
    { geometry: { type: "ellipse", x: 50, y: 0, w: 20, h: 20 }, op: "combine" },
  ],
  fill: [1, 0, 0, 1],
  stroke: null,
};

describe("writing an edited path back into a shape layer", () => {
  const { path, items } = shapePath(shape);

  it("keeps untouched and moved items live", () => {
    const moved = translatePath(path, 5, 7, new Set([0]));
    const out = shapeFromPath(shape, items, path, moved);
    expect(out.items[0]?.geometry).toEqual({
      type: "rect",
      x: 5,
      y: 7,
      w: 40,
      h: 20,
      radii: [4, 4, 4, 4],
    });
    expect(out.items[1]).toBe(shape.items[1]);
  });

  it("turns a reshaped item into a path, and drops one with no anchors left", () => {
    let edited = structuredClone(path);
    const node = edited.subpaths[1]?.nodes[0];
    if (node) node.at = [60, -10];
    let out = shapeFromPath(shape, items, path, edited);
    expect(out.items[1]?.geometry.type).toBe("path");
    expect(out.items[0]?.geometry.type).toBe("rect");
    edited = structuredClone(path);
    for (let i = 3; i >= 0; i--) edited = deleteAnchor(edited, 1, i);
    out = shapeFromPath(shape, items, path, edited);
    expect(out.items).toHaveLength(1);
  });

  it("changes only the operation of a live item, and adds new subpaths as items", () => {
    const edited = structuredClone(path);
    const sub = edited.subpaths[1];
    if (sub) sub.op = "subtract";
    edited.subpaths.push({
      nodes: [corner([0, 0]), corner([5, 5]), corner([0, 5])],
      closed: true,
      op: "exclude",
    });
    const out = shapeFromPath(shape, items, path, edited);
    expect(out.items[1]).toEqual({ ...shape.items[1], op: "subtract" });
    expect(out.items[2]?.op).toBe("exclude");
    expect(out.items[2]?.geometry.type).toBe("path");
  });
});

describe("path commands", () => {
  const state = {
    paths: [{ id: 3, name: "Work Path", work: true, path: { subpaths: [] } }],
    layers: [],
  } as unknown as ImageState;

  it("saves the work path under its id and picks fresh ids past every path", () => {
    expect(freshPathId(state)).toBe(4);
    const empty = { subpaths: [{ nodes: [], closed: false, op: "combine" as const }] };
    expect(commandFor(state, { kind: "saved", id: 3, work: true }, empty, null)).toEqual({
      kind: "image.path.save",
      params: { id: 3, path: { subpaths: [] }, work: true },
    });
  });
});
