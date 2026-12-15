import { describe, expect, it } from "vitest";

import type { ImageState } from "../../../bindings/ImageState";
import type { SubPath } from "../../../bindings/SubPath";
import {
  defaultTypeStyle,
  dragBox,
  featureList,
  featureName,
  featureOn,
  flatten,
  frameCorners,
  nearestOnLine,
  newText,
  pathAt,
} from "./textModel";

const line = (pts: [number, number][], closed = false): SubPath => ({
  nodes: pts.map((p) => ({ at: p, handleIn: p, handleOut: p, smooth: false })),
  closed,
  op: "combine",
});

describe("new text", () => {
  it("makes point text at a click and paragraph text in a dragged box", () => {
    const point = newText(defaultTypeStyle, [10, 20], null);
    expect(point.frame).toEqual({ type: "point", x: 10, y: 20 });
    expect(point.text).toBe("");
    const box = newText(defaultTypeStyle, [0, 0], dragBox([50, 80], [10, 20]));
    expect(box.frame).toEqual({ type: "box", x: 10, y: 20, w: 40, h: 60 });
    expect(frameCorners(box)).toEqual([
      [10, 20],
      [50, 20],
      [50, 80],
      [10, 80],
    ]);
    expect(frameCorners(point)).toBeNull();
  });

  it("names features and knows which are on by default", () => {
    expect(featureName("smcp")).toBe("Small caps");
    expect(featureName("ss03")).toBe("Stylistic set 3");
    expect(featureName("cv11")).toBe("Character variant 11");
    expect(featureName("xyzw")).toBe("xyzw");
    expect(featureOn({}, "liga")).toBe(true);
    expect(featureOn({ liga: 0 }, "liga")).toBe(false);
    expect(featureOn({}, "smcp")).toBe(false);
    expect(featureList(["ss02", "aalt", "smcp", "liga", "ss01"])).toEqual([
      "liga",
      "kern",
      "smcp",
      "ss01",
      "ss02",
    ]);
  });
});

describe("text on a path", () => {
  it("cuts curves into pieces and drops a closed path's repeated first point", () => {
    const curve: SubPath = {
      nodes: [
        { at: [0, 0], handleIn: [0, 0], handleOut: [0, 30], smooth: false },
        { at: [30, 30], handleIn: [0, 30], handleOut: [30, 30], smooth: false },
      ],
      closed: false,
      op: "combine",
    };
    const pts = flatten(curve);
    expect(pts.length).toBeGreaterThan(10);
    expect(pts.at(-1)).toEqual([30, 30]);
    const square = flatten(
      line(
        [
          [0, 0],
          [10, 0],
          [10, 10],
          [0, 10],
        ],
        true,
      ),
    );
    expect(square).toEqual([
      [0, 0],
      [10, 0],
      [10, 10],
      [0, 10],
    ]);
  });

  it("finds how far along a path a click is", () => {
    const pts: [number, number][] = [
      [0, 0],
      [100, 0],
      [100, 100],
    ];
    expect(nearestOnLine(pts, [40, 3])).toEqual({ dist: 3, along: 40 });
    expect(nearestOnLine(pts, [104, 50])).toEqual({ dist: 4, along: 150 });
  });

  it("picks the saved path under the pointer, within the tolerance", () => {
    const state = {
      layers: [],
      paths: [
        {
          id: 1,
          name: "Path 1",
          path: {
            subpaths: [
              line([
                [0, 50],
                [200, 50],
              ]),
            ],
          },
        },
      ],
    } as unknown as ImageState;
    const hit = pathAt(state, [60, 54], 6);
    expect(hit?.offset).toBeCloseTo(60);
    expect(pathAt(state, [60, 70], 6)).toBeNull();
  });

  it("picks up the pen's work path and live shapes", () => {
    const shapeLayer = {
      visible: true,
      name: "Ellipse 1",
      children: [],
      vectorMask: null,
      shape: {
        items: [{ geometry: { type: "ellipse", x: 0, y: 200, w: 100, h: 100 }, op: "combine" }],
        fill: null,
        stroke: null,
      },
    };
    const state = {
      layers: [shapeLayer],
      paths: [
        {
          id: 4,
          name: "Work Path",
          work: true,
          path: {
            subpaths: [
              line([
                [0, 100],
                [200, 100],
              ]),
            ],
          },
        },
      ],
    } as unknown as ImageState;
    expect(pathAt(state, [30, 102], 6)?.offset).toBeCloseTo(30);
    // the ellipse's first anchor is at its top, so a click there is at the start
    expect(pathAt(state, [50, 201], 6)?.offset).toBeCloseTo(0, 0);
  });
});
