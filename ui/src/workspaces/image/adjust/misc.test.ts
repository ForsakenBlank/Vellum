import { describe, expect, it, vi } from "vitest";

import type { GradientStop } from "../../../bindings/GradientStop";
import type { LayerState } from "../../../bindings/LayerState";
import type { Preset } from "../../../bindings/Preset";
import { belowKey } from "./histogram";
import { addStop, colorAt, gradientCss, moveStop, removeStop } from "./gradientMath";
import { createPatchQueue } from "./patchQueue";
import { deletePreset, presetsFor, savePreset } from "./presets";
import { wheelFromPoint, wheelPoint } from "./wheelMath";

function memory() {
  const data = new Map<string, string>();
  return {
    getItem: (k: string) => data.get(k) ?? null,
    setItem: (k: string, v: string) => void data.set(k, v),
  };
}

describe("presets", () => {
  const built: Preset[] = [
    {
      kind: "effect.curves",
      name: "Strong contrast",
      params: { rgb: { type: "curve", value: [] } },
    },
    { kind: "effect.levels", name: "Lighter", params: {} },
  ];

  it("lists built in presets for the adjustment first, then saved ones", () => {
    const store = memory();
    expect(
      savePreset("effect.curves", "Mine", { x: { type: "bool", value: true } }, built, store),
    ).toBe(true);
    const list = presetsFor("effect.curves", built, store);
    expect(list.map((p) => [p.name, p.builtIn])).toEqual([
      ["Strong contrast", true],
      ["Mine", false],
    ]);
    expect(presetsFor("effect.levels", built, store).map((p) => p.name)).toEqual(["Lighter"]);
  });

  it("replaces a saved preset of the same name and refuses built in names and blanks", () => {
    const store = memory();
    savePreset("effect.curves", "Mine", { a: { type: "bool", value: true } }, built, store);
    savePreset("effect.curves", " Mine ", { a: { type: "bool", value: false } }, built, store);
    const saved = presetsFor("effect.curves", [], store);
    expect(saved).toHaveLength(1);
    expect(saved[0]?.params.a).toEqual({ type: "bool", value: false });
    expect(savePreset("effect.curves", "Strong contrast", {}, built, store)).toBe(false);
    expect(savePreset("effect.curves", "   ", {}, built, store)).toBe(false);
  });

  it("deletes a saved preset and keeps the others", () => {
    const store = memory();
    savePreset("effect.curves", "A", {}, built, store);
    savePreset("effect.curves", "B", {}, built, store);
    deletePreset("effect.curves", "A", store);
    expect(presetsFor("effect.curves", [], store).map((p) => p.name)).toEqual(["B"]);
  });

  it("survives storage holding rubbish", () => {
    const store = memory();
    store.setItem("vellum.adjustmentPresets", "not json");
    expect(presetsFor("effect.curves", built, store)).toHaveLength(1);
    store.setItem("vellum.adjustmentPresets", "[1,2]");
    expect(presetsFor("effect.curves", built, store)).toHaveLength(1);
  });
});

describe("patch queue", () => {
  it("sends one request at a time and folds what arrives meanwhile into the next", async () => {
    const sent: unknown[] = [];
    let release: () => void = () => undefined;
    const send = vi.fn((patch: Record<string, number>) => {
      sent.push(patch);
      return new Promise<void>((resolve) => {
        release = resolve;
      });
    });
    const idle = vi.fn();
    const queue = createPatchQueue(send, idle);
    queue.push({ a: 1 });
    queue.push({ a: 2 });
    queue.push({ b: 3 });
    expect(sent).toEqual([{ a: 1 }]);
    expect(queue.busy()).toBe(true);
    release();
    await vi.waitFor(() => {
      expect(sent).toEqual([{ a: 1 }, { a: 2, b: 3 }]);
    });
    release();
    await vi.waitFor(() => {
      expect(idle).toHaveBeenCalledTimes(1);
    });
    expect(queue.busy()).toBe(false);
  });

  it("keeps going after a request fails", async () => {
    const send = vi
      .fn<(p: Record<string, number>) => Promise<void>>()
      .mockRejectedValueOnce(new Error("no"))
      .mockResolvedValue(undefined);
    const queue = createPatchQueue(send);
    queue.push({ a: 1 });
    queue.push({ a: 2 });
    await vi.waitFor(() => {
      expect(send).toHaveBeenCalledTimes(2);
    });
  });
});

describe("colour wheels", () => {
  it("round trips a hue and saturation through a point", () => {
    for (const [hue, sat] of [
      [0, 50],
      [90, 100],
      [200, 25],
      [315, 80],
    ] as const) {
      const [x, y] = wheelPoint(hue, sat, 60);
      const back = wheelFromPoint(x, y, 60);
      expect(back.hue).toBe(hue);
      expect(back.saturation).toBe(sat);
    }
  });
  it("puts red at the top and blue at the left of the bottom half turn", () => {
    const [x, y] = wheelPoint(0, 100, 50);
    expect(x).toBeCloseTo(0, 6);
    expect(y).toBeCloseTo(-50, 6);
    const [bx] = wheelPoint(270, 100, 50);
    expect(bx).toBeCloseTo(-50, 6);
  });
  it("holds the pointer inside the wheel", () => {
    expect(wheelFromPoint(500, 0, 50).saturation).toBe(100);
    expect(wheelFromPoint(0, 0, 50).saturation).toBe(0);
  });
});

describe("gradient stops", () => {
  const stops: GradientStop[] = [
    { offset: 0, color: [0, 0, 0, 1] },
    { offset: 1, color: [1, 1, 1, 1] },
  ];
  it("mixes the colour between stops", () => {
    expect(colorAt(stops, 0.25)).toEqual([0.25, 0.25, 0.25, 1]);
    expect(colorAt(stops, -1)).toEqual([0, 0, 0, 1]);
  });
  it("adds a stop in the middle of the widest gap, with the colour already there", () => {
    const { stops: next, index } = addStop(stops, undefined);
    expect(next).toHaveLength(3);
    expect(next[index]?.offset).toBe(0.5);
    expect(next[index]?.color).toEqual([0.5, 0.5, 0.5, 1]);
  });
  it("keeps stops sorted when one is dragged past another", () => {
    const three = addStop(stops, 0.5).stops;
    const moved = moveStop(three, 0, 0.8);
    expect(moved.stops.map((s) => s.offset)).toEqual([0.5, 0.8, 1]);
    expect(moved.index).toBe(1);
  });
  it("keeps at least two stops", () => {
    expect(removeStop(stops, 0)).toHaveLength(2);
    expect(removeStop(addStop(stops, 0.5).stops, 1)).toHaveLength(2);
  });
  it("makes a css gradient", () => {
    expect(gradientCss(stops)).toBe("linear-gradient(to right, #000000 0.0%, #ffffff 100.0%)");
  });
});

describe("the histogram key", () => {
  const layer = (id: number, extra: Partial<LayerState> = {}): LayerState =>
    ({
      id,
      name: `L${String(id)}`,
      visible: true,
      opacity: 1,
      fill: 1,
      blend: "normal",
      group: false,
      children: [],
      pixels: null,
      mask: null,
      adjustment: null,
      fillLayer: null,
      ...extra,
    }) as unknown as LayerState;

  it("ignores the layer itself and what is above it", () => {
    const base = [layer(1), layer(2), layer(3)];
    const key = belowKey(base, 2);
    expect(belowKey([layer(1), layer(2, { opacity: 0.2 }), layer(3, { visible: false })], 2)).toBe(
      key,
    );
  });
  it("changes when a layer below changes", () => {
    const key = belowKey([layer(1), layer(2)], 2);
    expect(belowKey([layer(1, { opacity: 0.5 }), layer(2)], 2)).not.toBe(key);
    expect(belowKey([layer(1, { visible: false }), layer(2)], 2)).not.toBe(key);
  });
});
