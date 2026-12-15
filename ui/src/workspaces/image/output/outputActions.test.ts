import { describe, expect, it } from "vitest";

import type { LayerState } from "../../../bindings/LayerState";
import { layerCount, photoshopName } from "./outputActions";

function layer(id: number, over: Partial<LayerState> = {}): LayerState {
  return {
    id,
    visible: true,
    group: false,
    adjustment: null,
    children: [],
    ...over,
  } as unknown as LayerState;
}

describe("photoshop file names", () => {
  it("adds .psd when the dialog left no extension and keeps psd and psb", () => {
    expect(photoshopName("/a/poster")).toBe("/a/poster.psd");
    expect(photoshopName("/a/poster.PSB")).toBe("/a/poster.PSB");
    expect(photoshopName("/a/poster.psd")).toBe("/a/poster.psd");
    expect(photoshopName("/a/poster.png")).toBe("/a/poster.png.psd");
  });
});

describe("how many layers export layers writes", () => {
  const layers = [
    layer(1),
    layer(2, { visible: false }),
    layer(3, { adjustment: {} as LayerState["adjustment"] }),
    layer(4, { group: true, children: [layer(5), layer(6, { visible: false })] }),
  ];
  it("counts visible layers, a group as one picture, and skips adjustments", () => {
    expect(layerCount(layers, { hidden: false, insideGroups: false })).toBe(2);
  });
  it("counts hidden layers when asked and the layers inside groups on their own", () => {
    expect(layerCount(layers, { hidden: true, insideGroups: false })).toBe(3);
    expect(layerCount(layers, { hidden: false, insideGroups: true })).toBe(2);
    expect(layerCount(layers, { hidden: true, insideGroups: true })).toBe(4);
  });
});
