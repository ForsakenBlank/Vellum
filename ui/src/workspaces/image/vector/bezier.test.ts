import { describe, expect, it } from "vitest";

import type { SubPath } from "../../../bindings/SubPath";
import type { VectorPath } from "../../../bindings/VectorPath";
import {
  type Pt,
  corner,
  cubicAt,
  curvatureSub,
  deleteAnchor,
  dist,
  hitNode,
  hitSegment,
  hitSub,
  insertAnchor,
  moveHandle,
  nearestOnSegment,
  opposite,
  pathFromLoops,
  pulledAnchor,
  samePath,
  segment,
  splitCubic,
  toggleSmooth,
  translatePath,
} from "./bezier";

const square = (x: number, y: number, s: number): SubPath => ({
  nodes: [corner([x, y]), corner([x + s, y]), corner([x + s, y + s]), corner([x, y + s])],
  closed: true,
  op: "combine",
});

// a quarter of a circle of radius 100 about the origin, as photoshop would draw it
const K = 0.5522848 * 100;
const arc: [Pt, Pt, Pt, Pt] = [
  [100, 0],
  [100, K],
  [K, 100],
  [0, 100],
];

describe("bezier hit testing", () => {
  it("finds the nearest point on a curve", () => {
    // the arc's middle is at 45 degrees, 100 from the origin
    const near = nearestOnSegment(arc, [200, 200]);
    expect(near.t).toBeCloseTo(0.5, 2);
    expect(Math.hypot(...near.at)).toBeCloseTo(100, 0);
    expect(near.dist).toBeCloseTo(Math.hypot(200, 200) - 100, 0);
    // past the ends it clamps to them
    expect(nearestOnSegment(arc, [150, -50]).t).toBe(0);
    expect(nearestOnSegment(arc, [-50, 150]).t).toBe(1);
  });

  it("hits segments only within the tolerance and says which one", () => {
    const path: VectorPath = { subpaths: [square(0, 0, 100), square(200, 0, 50)] };
    const hit = hitSegment(path, [50, 103], 4);
    expect(hit).toMatchObject({ sub: 0, seg: 2 });
    expect(hit?.t).toBeCloseTo(0.5, 3);
    expect(hitSegment(path, [50, 110], 4)).toBeNull();
    expect(hitSegment(path, [251, 25], 2)).toMatchObject({ sub: 1, seg: 1 });
    // the closing segment of a closed subpath counts, an open one has none
    expect(hitSegment(path, [0, 50], 1)).toMatchObject({ sub: 0, seg: 3 });
    const open: VectorPath = { subpaths: [{ ...square(0, 0, 100), closed: false }] };
    expect(hitSegment(open, [0, 50], 1)).toBeNull();
  });

  it("prefers anchors and shows handles only where asked", () => {
    const node = {
      at: [50, 50] as Pt,
      handleIn: [40, 50] as Pt,
      handleOut: [60, 50] as Pt,
      smooth: true,
    };
    const path: VectorPath = {
      subpaths: [{ nodes: [node, corner([100, 50])], closed: false, op: "combine" }],
    };
    expect(hitNode(path, [51, 50], 3)).toEqual({ sub: 0, node: 0, part: "anchor" });
    expect(hitNode(path, [60, 51], 3)).toBeNull();
    expect(hitNode(path, [60, 51], 3, () => true)).toEqual({ sub: 0, node: 0, part: "out" });
    expect(hitNode(path, [41, 50], 3, () => true)).toEqual({ sub: 0, node: 0, part: "in" });
  });

  it("finds a subpath by its edge or its inside", () => {
    const path: VectorPath = { subpaths: [square(0, 0, 100), square(200, 0, 50)] };
    expect(hitSub(path, [50, 50], 2)).toBe(0);
    expect(hitSub(path, [225, 25], 2)).toBe(1);
    expect(hitSub(path, [150, 50], 2)).toBeNull();
  });
});

describe("handle maths", () => {
  it("splits a curve without changing it", () => {
    const { left, right } = splitCubic(...arc, 0.3);
    expect(left[3]).toEqual(right[0]);
    const at = cubicAt(...arc, 0.3);
    expect(dist(left[3], at)).toBeLessThan(1e-9);
    // a point on the left half at its own 0.5 is the whole curve at 0.15
    expect(dist(cubicAt(...left, 0.5), cubicAt(...arc, 0.15))).toBeLessThan(1e-9);
    expect(dist(cubicAt(...right, 0.5), cubicAt(...arc, 0.65))).toBeLessThan(1e-9);
  });

  it("adds an anchor on a curve and deletes it again", () => {
    const sub: SubPath = {
      nodes: [
        { at: arc[0], handleIn: arc[0], handleOut: arc[1], smooth: false },
        { at: arc[3], handleIn: arc[2], handleOut: arc[3], smooth: false },
      ],
      closed: false,
      op: "combine",
    };
    const path: VectorPath = { subpaths: [sub] };
    const added = insertAnchor(path, 0, 0, 0.5);
    const s = added.subpaths[0] as SubPath;
    expect(s.nodes).toHaveLength(3);
    expect(Math.hypot(...(s.nodes[1]?.at ?? [0, 0]))).toBeCloseTo(100, 0);
    expect(s.nodes[1]?.smooth).toBe(true);
    // the two halves trace the same quarter circle
    const firstHalf = segment(s, 0);
    expect(firstHalf && Math.hypot(...cubicAt(...firstHalf, 0.5))).toBeCloseTo(100, 0);
    // the original is untouched
    expect(path.subpaths[0]?.nodes).toHaveLength(2);
    const removed = deleteAnchor(added, 0, 1);
    expect(removed.subpaths[0]?.nodes).toHaveLength(2);
    // a straight segment gets a plain corner in the middle
    const box: VectorPath = { subpaths: [square(0, 0, 100)] };
    const aim = hitSegment(box, [25, 1], 2);
    const straight = insertAnchor(box, 0, 0, aim?.t ?? 0);
    const mid = straight.subpaths[0]?.nodes[1];
    expect(mid?.at[0]).toBeCloseTo(25, 3);
    expect(mid?.handleIn).toEqual(mid?.at);
    expect(mid?.smooth).toBe(false);
  });

  it("keeps smooth handles in line and lets alt break them", () => {
    const node = {
      at: [0, 0] as Pt,
      handleIn: [-10, 0] as Pt,
      handleOut: [20, 0] as Pt,
      smooth: true,
    };
    const turned = moveHandle(node, "out", [0, 30], false);
    expect(turned.handleOut).toEqual([0, 30]);
    // the in handle swings to the far side and keeps its own length
    expect(turned.handleIn[0]).toBeCloseTo(0);
    expect(turned.handleIn[1]).toBeCloseTo(-10);
    expect(turned.smooth).toBe(true);
    const broken = moveHandle(node, "out", [0, 30], true);
    expect(broken.handleIn).toEqual([-10, 0]);
    expect(broken.smooth).toBe(false);
    expect(opposite([0, 0], [3, 4], [1, 0], true)).toEqual([-3, -4]);
  });

  it("pulls out mirrored handles with the pen, or one handle with alt", () => {
    expect(pulledAnchor([10, 10], [20, 15], null)).toEqual({
      at: [10, 10],
      handleIn: [0, 5],
      handleOut: [20, 15],
      smooth: true,
    });
    expect(pulledAnchor([10, 10], [20, 15], [10, 10]).handleIn).toEqual([10, 10]);
    expect(pulledAnchor([10, 10], [10, 10], null)).toEqual(corner([10, 10]));
  });

  it("gives curvature pen points handles along their neighbours", () => {
    const sub = curvatureSub(
      [
        [0, 0],
        [50, 50],
        [100, 0],
      ],
      new Set(),
      false,
    );
    const mid = sub.nodes[1];
    // the middle point's handles lie flat, between its neighbours' heights
    expect(mid?.handleIn[1]).toBeCloseTo(50);
    expect(mid?.handleOut[1]).toBeCloseTo(50);
    expect(mid?.handleIn[0]).toBeLessThan(50);
    expect(mid?.handleOut[0]).toBeGreaterThan(50);
    const sharp = curvatureSub(
      [
        [0, 0],
        [50, 50],
        [100, 0],
      ],
      new Set([1]),
      false,
    );
    expect(sharp.nodes[1]).toEqual(corner([50, 50]));
    // alt clicking an anchor turns a corner smooth and back
    const smooth = toggleSmooth(sharp, 1);
    expect(smooth?.smooth).toBe(true);
    expect(
      toggleSmooth(
        { ...sharp, nodes: [sharp.nodes[0] as never, smooth as never, sharp.nodes[2] as never] },
        1,
      ),
    ).toEqual(corner([50, 50]));
  });

  it("moves chosen subpaths and compares paths after a float trip", () => {
    const path: VectorPath = { subpaths: [square(0, 0, 10), square(20, 0, 10)] };
    const moved = translatePath(path, 5, 1, new Set([1]));
    expect(moved.subpaths[0]).toEqual(path.subpaths[0]);
    expect(moved.subpaths[1]?.nodes[0]?.at).toEqual([25, 1]);
    const rounded = translatePath(path, Math.fround(0.1) - 0.1, 0);
    expect(samePath(path, rounded)).toBe(true);
    expect(samePath(path, moved)).toBe(false);
  });

  it("turns outline loops into a few corners", () => {
    const loop: Pt[] = [];
    for (let x = 0; x < 10; x++) loop.push([x, 0]);
    for (let y = 0; y < 10; y++) loop.push([10, y]);
    for (let x = 10; x > 0; x--) loop.push([x, 10]);
    for (let y = 10; y > 0; y--) loop.push([0, y]);
    const path = pathFromLoops([loop]);
    expect(path.subpaths).toHaveLength(1);
    expect(path.subpaths[0]?.closed).toBe(true);
    expect(path.subpaths[0]?.nodes.map((n) => n.at)).toEqual([
      [0, 0],
      [10, 0],
      [10, 10],
      [0, 10],
    ]);
  });
});
