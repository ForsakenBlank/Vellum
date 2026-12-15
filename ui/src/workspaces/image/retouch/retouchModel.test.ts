import { describe, expect, it } from "vitest";

import { defaultBrush, defaultRetouchBrush, defaultTools } from "../store";
import {
  HEAL_KINDS,
  RED_EYE_CLICK_SIZE,
  brushToolFor,
  insideLoops,
  isRetouchTool,
  needsSource,
  redEyeBox,
  retouchKind,
  strokeSettings,
  usesSelection,
} from "./retouchModel";

describe("which retouching tool is picked", () => {
  it("follows the group's kind", () => {
    expect(retouchKind({ ...defaultTools, tool: "clone" })).toBe("clone");
    expect(retouchKind({ ...defaultTools, tool: "heal", healKind: "patch" })).toBe("patch");
    expect(retouchKind({ ...defaultTools, tool: "tone", toneKind: "burn" })).toBe("burn");
    expect(retouchKind({ ...defaultTools, tool: "blur", blurKind: "smudge" })).toBe("smudge");
    expect(retouchKind({ ...defaultTools, tool: "brush" })).toBeNull();
  });

  it("knows the groups", () => {
    expect(isRetouchTool("heal")).toBe(true);
    expect(isRetouchTool("eraser")).toBe(false);
    expect(HEAL_KINDS).toEqual(["spot", "heal", "patch", "move", "redEye"]);
  });

  it("asks the engine for the right brush, or none for the selection tools", () => {
    expect(brushToolFor("clone")).toBe("cloneStamp");
    expect(brushToolFor("heal")).toBe("healing");
    expect(brushToolFor("spot")).toBe("spotHealing");
    expect(brushToolFor("sharpen")).toBe("sharpen");
    expect(brushToolFor("patch")).toBeNull();
    expect(brushToolFor("move")).toBeNull();
    expect(brushToolFor("redEye")).toBeNull();
    expect(usesSelection("patch")).toBe(true);
    expect(usesSelection("clone")).toBe(false);
  });

  it("only clone and the healing brush need a source", () => {
    expect(needsSource("clone")).toBe(true);
    expect(needsSource("heal")).toBe(true);
    expect(needsSource("spot")).toBe(false);
    expect(needsSource("dodge")).toBe(false);
  });
});

describe("stroke settings", () => {
  const extra = {
    offset: [12, -4] as [number, number],
    foreground: [1, 0, 0] as [number, number, number],
    background: [0, 0, 1] as [number, number, number],
    seed: 7,
  };

  it("carries the offset and keeps the brush options", () => {
    const base = {
      ...defaultRetouchBrush,
      size: 90,
      retouch: { ...defaultRetouchBrush.retouch, sampleAll: true },
    };
    const s = strokeSettings("clone", base, extra);
    expect(s?.tool).toBe("cloneStamp");
    expect(s?.size).toBe(90);
    expect(s?.retouch.offset).toEqual([12, -4]);
    expect(s?.retouch.sampleAll).toBe(true);
    expect(s?.color).toEqual([1, 0, 0]);
    expect(s?.seed).toBe(7);
  });

  it("does not change the plain brush's settings", () => {
    strokeSettings("burn", defaultRetouchBrush, extra);
    expect(defaultBrush.retouch.offset).toEqual([0, 0]);
    expect(defaultRetouchBrush.retouch.offset).toEqual([0, 0]);
  });

  it("makes nothing for tools that work on a selection", () => {
    expect(strokeSettings("patch", defaultRetouchBrush, extra)).toBeNull();
  });
});

describe("red eye box", () => {
  const canvas = { width: 400, height: 300 };

  it("takes a dragged box whichever way it was dragged", () => {
    expect(redEyeBox([50, 80], [20, 40], canvas)).toEqual({ x: 20, y: 40, w: 30, h: 40 });
  });

  it("makes a square round a click", () => {
    const box = redEyeBox([200, 150], [200, 150], canvas);
    expect(box).toEqual({
      x: 200 - RED_EYE_CLICK_SIZE / 2,
      y: 150 - RED_EYE_CLICK_SIZE / 2,
      w: RED_EYE_CLICK_SIZE,
      h: RED_EYE_CLICK_SIZE,
    });
  });

  it("stays inside the picture", () => {
    expect(redEyeBox([-30, -30], [500, 200], canvas)).toEqual({ x: 0, y: 0, w: 400, h: 200 });
    expect(redEyeBox([900, 900], [950, 950], canvas)).toBeNull();
  });
});

describe("telling a drag on the selection from a new one", () => {
  const square: [number, number][] = [
    [10, 10],
    [50, 10],
    [50, 50],
    [10, 50],
  ];
  it("is inside a loop", () => {
    expect(insideLoops([square], 30, 30)).toBe(true);
    expect(insideLoops([square], 60, 30)).toBe(false);
    expect(insideLoops([], 30, 30)).toBe(false);
  });

  it("treats a hole as outside", () => {
    const hole: [number, number][] = [
      [20, 20],
      [40, 20],
      [40, 40],
      [20, 40],
    ];
    expect(insideLoops([square, hole], 30, 30)).toBe(false);
    expect(insideLoops([square, hole], 15, 15)).toBe(true);
  });
});
