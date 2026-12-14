import { describe, expect, it } from "vitest";

import {
  GAMMA_MAX,
  GAMMA_MIN,
  applyLevels,
  autoLevels,
  defaultLevels,
  gammaToPosition,
  midtoneLevel,
  positionToGamma,
  setInputBlack,
  setInputWhite,
  setMidtoneAt,
  setOutputBlack,
  setOutputWhite,
} from "./levelsMath";
import { levelsFromParams, levelsPatch } from "./levelsParams";

describe("levels", () => {
  it("is the identity by default", () => {
    for (const x of [0, 0.3, 0.77, 1]) expect(applyLevels(defaultLevels, x)).toBeCloseTo(x, 6);
  });

  it("puts the midtone slider half way for gamma 1", () => {
    expect(gammaToPosition(1)).toBeCloseTo(0.5, 6);
    expect(midtoneLevel(defaultLevels)).toBeCloseTo(127.5, 6);
  });

  it("turns slider position and gamma into each other", () => {
    for (const g of [0.1, 0.5, 1, 1.8, 4.2]) {
      expect(positionToGamma(gammaToPosition(g))).toBeCloseTo(g, 4);
    }
    // the slider cannot reach the very ends, so the gamma stops just short of its limits
    expect(positionToGamma(0)).toBeCloseTo(9.97, 1);
    expect(positionToGamma(0)).toBeLessThanOrEqual(GAMMA_MAX);
    expect(positionToGamma(1)).toBe(GAMMA_MIN);
  });

  it("maps the slider's input to half grey, like the engine", () => {
    const l = { ...defaultLevels, inputBlack: 20, inputWhite: 220, gamma: 2 };
    expect(applyLevels(l, midtoneLevel(l) / 255)).toBeCloseTo(0.5, 5);
  });

  it("keeps the black point under the white point", () => {
    const l = { ...defaultLevels, inputBlack: 10, inputWhite: 100 };
    expect(setInputBlack(l, 300).inputBlack).toBe(99);
    expect(setInputWhite(l, 0).inputWhite).toBe(11);
    expect(setInputBlack(l, -5).inputBlack).toBe(0);
    expect(setInputWhite(l, 999).inputWhite).toBe(255);
  });

  it("moves the midtone slider to a level and back", () => {
    const l = { ...defaultLevels, inputBlack: 50, inputWhite: 150 };
    const moved = setMidtoneAt(l, 70);
    expect(moved.gamma).toBeGreaterThan(1);
    expect(midtoneLevel(moved)).toBeCloseTo(70, 0);
  });

  it("stretches and compresses with the output sliders", () => {
    const l = setOutputWhite(setOutputBlack(defaultLevels, 51), 204);
    expect(applyLevels(l, 0)).toBeCloseTo(0.2, 6);
    expect(applyLevels(l, 1)).toBeCloseTo(0.8, 6);
  });

  it("finds black and white points for the auto button", () => {
    const counts = new Array<number>(256).fill(0);
    for (let i = 30; i <= 200; i++) counts[i] = 100;
    const l = autoLevels(counts, 0);
    expect(l.inputBlack).toBe(30);
    expect(l.inputWhite).toBe(200);
    expect(autoLevels(new Array<number>(256).fill(0))).toEqual(defaultLevels);
    // a flat picture has nothing to stretch
    const flat = new Array<number>(256).fill(0);
    flat[128] = 500;
    expect(autoLevels(flat)).toEqual(defaultLevels);
  });
});

describe("levels parameters", () => {
  it("reads the five parameters, with defaults for the missing ones", () => {
    expect(levelsFromParams({})).toEqual(defaultLevels);
    expect(
      levelsFromParams({
        input_black: { type: "float", value: 12 },
        gamma: { type: "float", value: 1.4 },
      }),
    ).toEqual({ ...defaultLevels, inputBlack: 12, gamma: 1.4 });
  });

  it("patches only what changed", () => {
    const after = { ...defaultLevels, inputWhite: 200, gamma: 1.2 };
    expect(levelsPatch(defaultLevels, after)).toEqual({
      input_white: { type: "float", value: 200 },
      gamma: { type: "float", value: 1.2 },
    });
    expect(levelsPatch(after, after)).toEqual({});
  });
});
