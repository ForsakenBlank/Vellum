import { describe, expect, it } from "vitest";

import type { Pattern } from "../../../bindings/Pattern";
import type { StylePreset } from "../../../bindings/StylePreset";
import {
  EMPTY_STYLE,
  GRADIENT,
  activeEffects,
  alignGradient,
  badgeText,
  isEmpty,
  isOn,
  normalizeStyle,
  patchEffect,
  sameStyle,
  setOn,
  styleShows,
} from "./styleModel";
import { deleteStyle, saveStyle, stylesList } from "./styleStore";

const patterns: Pattern[] = [{ name: "Dots", width: 1, height: 1, pixels: [[0, 0, 0, 1]] }];

function memory() {
  const data = new Map<string, string>();
  return {
    getItem: (k: string) => data.get(k) ?? null,
    setItem: (k: string, v: string) => {
      data.set(k, v);
    },
  };
}

describe("ticking effects", () => {
  it("starts an effect with its defaults the first time and keeps it when unticked", () => {
    const on = setOn(EMPTY_STYLE, "dropShadow", true, patterns);
    expect(on.dropShadow?.blend).toEqual({ enabled: true, mode: "multiply", opacity: 0.75 });
    expect(isOn(on, "dropShadow")).toBe(true);
    const off = setOn(on, "dropShadow", false, patterns);
    expect(off.dropShadow).not.toBeNull();
    expect(isOn(off, "dropShadow")).toBe(false);
    expect(isEmpty(off)).toBe(false);
    // ticking it again brings back the settings it had
    expect(
      setOn(patchEffect(off, "dropShadow", { size: 40 }), "dropShadow", true, patterns),
    ).toMatchObject({ dropShadow: { size: 40 } });
  });

  it("ticks bevel's highlight and shadow together", () => {
    const on = setOn(EMPTY_STYLE, "bevel", true, patterns);
    expect(on.bevel?.highlight.enabled && on.bevel.shadow.enabled).toBe(true);
    const off = setOn(on, "bevel", false, patterns);
    expect(isOn(off, "bevel")).toBe(false);
    expect(styleShows(off)).toBe(false);
  });

  it("will not start a pattern overlay with no pattern to use", () => {
    expect(setOn(EMPTY_STYLE, "patternOverlay", true, [])).toEqual(EMPTY_STYLE);
    expect(setOn(EMPTY_STYLE, "patternOverlay", true, patterns).patternOverlay?.pattern.name).toBe(
      "Dots",
    );
  });

  it("patching an effect that is not there changes nothing", () => {
    expect(patchEffect(EMPTY_STYLE, "stroke", { size: 9 })).toBe(EMPTY_STYLE);
  });
});

describe("what a style shows", () => {
  it("follows the engine: hidden, switched off and faded to nothing do not show", () => {
    const style = setOn(EMPTY_STYLE, "stroke", true, patterns);
    const faded = patchEffect(style, "stroke", {
      blend: { enabled: true, mode: "normal", opacity: 0 },
    });
    expect(styleShows(style)).toBe(true);
    expect(styleShows({ ...style, hidden: true })).toBe(false);
    expect(styleShows(faded)).toBe(false);
    expect(styleShows(null)).toBe(false);
  });

  it("names the ticked effects in the dialog's order for the badge", () => {
    let style = setOn(EMPTY_STYLE, "dropShadow", true, patterns);
    style = setOn(style, "stroke", true, patterns);
    style = setOn(style, "satin", false, patterns);
    expect(activeEffects(style)).toEqual(["Stroke", "Drop shadow"]);
    expect(badgeText({ ...style, hidden: true })).toBe("Stroke, Drop shadow (hidden)");
    expect(badgeText(null)).toMatch(/No effects/);
  });

  it("fills in what an older saved style lacked", () => {
    expect(normalizeStyle({ hidden: true })).toEqual({ ...EMPTY_STYLE, hidden: true });
    expect(normalizeStyle(null)).toEqual(EMPTY_STYLE);
  });

  it("compares by settings", () => {
    const a = setOn(EMPTY_STYLE, "stroke", true, patterns);
    expect(sameStyle(a, structuredClone(a))).toBe(true);
    expect(sameStyle(a, patchEffect(a, "stroke", { size: 4 }))).toBe(false);
  });
});

describe("aligning a gradient with a layer", () => {
  const canvas = { width: 1000, height: 500 };
  it("centres on the layer and spans its box for a linear gradient", () => {
    const g = alignGradient({ ...GRADIENT, angle: 0 }, { x: 100, y: 50, w: 200, h: 100 }, canvas);
    expect(g.offset).toEqual([100 + 100 - 500, 50 + 50 - 250]);
    // a left to right gradient spans the width: 200 of 1000
    expect(g.scale).toBeCloseTo(20, 5);
    const down = alignGradient({ ...GRADIENT, angle: 90 }, { x: 0, y: 0, w: 200, h: 100 }, canvas);
    expect(down.scale).toBeCloseTo(20, 5);
  });
  it("uses the diagonal for the other kinds", () => {
    const g = alignGradient(
      { ...GRADIENT, kind: "radial" },
      { x: 0, y: 0, w: 300, h: 400 },
      { width: 600, height: 800 },
    );
    expect(g.scale).toBeCloseTo(50, 5);
  });
  it("leaves it alone when the layer has no pixels", () => {
    expect(alignGradient(GRADIENT, { x: 0, y: 0, w: 0, h: 0 }, canvas)).toBe(GRADIENT);
  });
});

describe("saved styles", () => {
  const builtIn: StylePreset[] = [{ name: "Outline", style: EMPTY_STYLE }];
  const style = setOn(EMPTY_STYLE, "dropShadow", true, patterns);

  it("lists built in styles first, then the ones saved here", () => {
    const store = memory();
    expect(saveStyle("Mine", style, builtIn, store)).toBe(true);
    const list = stylesList(builtIn, store);
    expect(list.map((p) => [p.name, p.builtIn])).toEqual([
      ["Outline", true],
      ["Mine", false],
    ]);
  });

  it("replaces a style of the same name and refuses built in names and blanks", () => {
    const store = memory();
    saveStyle("Mine", style, builtIn, store);
    saveStyle("Mine", patchEffect(style, "dropShadow", { size: 30 }), builtIn, store);
    expect(stylesList(builtIn, store).filter((p) => p.name === "Mine")).toHaveLength(1);
    expect(saveStyle("Outline", style, builtIn, store)).toBe(false);
    expect(saveStyle("   ", style, builtIn, store)).toBe(false);
  });

  it("deletes saved styles and survives bad storage", () => {
    const store = memory();
    saveStyle("Mine", style, builtIn, store);
    deleteStyle("Mine", store);
    expect(stylesList(builtIn, store)).toHaveLength(1);
    store.setItem("vellum.layerStyles", "{not json");
    expect(stylesList(builtIn, store)).toHaveLength(1);
  });
});
