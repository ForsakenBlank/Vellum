import { describe, expect, it } from "vitest";

import {
  MAX_PIXELS,
  MAX_SIDE,
  centreOf,
  clampCamera,
  fitCamera,
  fitZoom,
  formatBytes,
  formatMillis,
  minZoom,
  pan,
  parseWebFrame,
  previewRegion,
  rectContains,
  scaledSize,
  visibleRect,
  webOptionsOf,
  zoomAt,
  zoomTo,
} from "./webModel";

function blob(meta: object, optimized: number[], original: number[]): ArrayBuffer {
  const json = new TextEncoder().encode(JSON.stringify(meta));
  const out = new Uint8Array(4 + json.length + optimized.length + original.length);
  new DataView(out.buffer).setUint32(0, json.length, true);
  out.set(json, 4);
  out.set(optimized, 4 + json.length);
  out.set(original, 4 + json.length + optimized.length);
  return out.buffer;
}

describe("taking apart a web frame", () => {
  const meta = {
    bytes: 1234,
    millis: 12,
    changes: ["Quality 70 out of 100."],
    width: 4,
    height: 2,
    view: { x: 1, y: 0, w: 2, h: 1 },
  };
  it("reads the numbers and both pictures' pixels", () => {
    const f = parseWebFrame(blob(meta, [1, 2, 3, 4, 5, 6, 7, 8], [9, 10, 11, 12, 13, 14, 15, 16]));
    expect(f.meta.bytes).toBe(1234);
    expect(f.meta.changes).toEqual(["Quality 70 out of 100."]);
    expect([...f.optimized]).toEqual([1, 2, 3, 4, 5, 6, 7, 8]);
    expect([...f.original]).toEqual([9, 10, 11, 12, 13, 14, 15, 16]);
  });
  it("refuses a blob whose pixels do not add up", () => {
    expect(() => parseWebFrame(blob(meta, [1, 2, 3, 4], [5, 6, 7, 8]))).toThrow(/damaged/);
    expect(() => parseWebFrame(new ArrayBuffer(2))).toThrow(/damaged/);
    const lying = new Uint8Array(8);
    new DataView(lying.buffer).setUint32(0, 999, true);
    expect(() => parseWebFrame(lying.buffer)).toThrow(/damaged/);
  });
});

describe("how much of the picture to ask for", () => {
  it("asks for all of a picture that is small enough", () => {
    expect(previewRegion({ w: 1000, h: 800 }, [10, 10])).toEqual({ x: 0, y: 0, w: 1000, h: 800 });
  });
  it("asks for a box around the point being looked at, inside the picture", () => {
    const big = { w: 6000, h: 4000 };
    expect(big.w * big.h).toBeGreaterThan(MAX_PIXELS);
    const middle = previewRegion(big, [3000, 2000]);
    expect(middle).toEqual({
      x: 3000 - MAX_SIDE / 2,
      y: 2000 - MAX_SIDE / 2,
      w: MAX_SIDE,
      h: MAX_SIDE,
    });
    expect(previewRegion(big, [0, 0])).toEqual({ x: 0, y: 0, w: MAX_SIDE, h: MAX_SIDE });
    const corner = previewRegion(big, [6000, 4000]);
    expect(corner.x + corner.w).toBe(6000);
    expect(corner.y + corner.h).toBe(4000);
  });
  it("scales sizes the way the engine rounds them", () => {
    expect(scaledSize(1001, 333, 50)).toEqual({ w: 501, h: 167 });
    expect(scaledSize(100, 100, 400)).toEqual({ w: 100, h: 100 });
  });
  it("knows when a region holds another", () => {
    const loaded = { x: 0, y: 0, w: 100, h: 100 };
    expect(rectContains(loaded, { x: 10, y: 10, w: 90, h: 90 })).toBe(true);
    expect(rectContains(loaded, { x: 10, y: 10, w: 91, h: 90 })).toBe(false);
  });
});

describe("the shared camera", () => {
  const pane = { w: 400, h: 300 };
  const size = { w: 800, h: 600 };
  it("fits without ever zooming past 100 percent", () => {
    expect(fitZoom(size, pane)).toBe(0.5);
    expect(fitZoom({ w: 100, h: 100 }, pane)).toBe(1);
    const cam = fitCamera(size, pane);
    expect(cam).toEqual({ zoom: 0.5, x: 0, y: 0 });
    // a small picture sits in the middle
    expect(fitCamera({ w: 100, h: 100 }, pane)).toEqual({ zoom: 1, x: 150, y: 100 });
  });
  it("keeps the point under the pointer still while zooming", () => {
    const cam = fitCamera(size, pane);
    const at: [number, number] = [100, 50];
    const before = [(at[0] - cam.x) / cam.zoom, (at[1] - cam.y) / cam.zoom];
    const next = zoomAt(cam, 2, at, size, pane);
    expect(next.zoom).toBe(1);
    expect([(at[0] - next.x) / next.zoom, (at[1] - next.y) / next.zoom]).toEqual(before);
  });
  it("stops zooming at the limits", () => {
    const cam = fitCamera(size, pane);
    expect(zoomAt(cam, 1000, [0, 0], size, pane).zoom).toBe(16);
    expect(zoomAt(cam, 0.0001, [0, 0], size, pane).zoom).toBeCloseTo(0.1);
    const huge = { w: 8000, h: 6000 };
    expect(minZoom(huge, pane)).toBeCloseTo(400 / MAX_SIDE);
  });
  it("pans only as far as the picture reaches", () => {
    const zoomed = zoomTo(fitCamera(size, pane), 1, size, pane);
    expect(pan(zoomed, 5000, 5000, size, pane)).toMatchObject({ x: 0, y: 0 });
    expect(pan(zoomed, -5000, -5000, size, pane)).toMatchObject({ x: 400 - 800, y: 300 - 600 });
    expect(clampCamera({ zoom: 1, x: -50, y: -20 }, size, pane)).toEqual({
      zoom: 1,
      x: -50,
      y: -20,
    });
  });
  it("says what part of the picture is on show", () => {
    const cam = { zoom: 2, x: -100, y: -40 };
    expect(visibleRect(cam, size, pane)).toEqual({ x: 50, y: 20, w: 200, h: 150 });
    expect(centreOf(cam, pane)).toEqual([150, 95]);
    expect(visibleRect(fitCamera(size, pane), size, pane)).toEqual({ x: 0, y: 0, w: 800, h: 600 });
  });
});

describe("settings and labels", () => {
  it("turns the dialog's draft into the engine's web options", () => {
    const draft = {
      options: {
        format: "webp" as const,
        quality: 55,
        target: null,
        background: [1, 1, 1] as [number, number, number],
        embedProfile: true,
      },
      fit: true,
      amount: 2.5,
      unit: "MB" as const,
    };
    expect(webOptionsOf(draft, 50)).toEqual({
      format: "webp",
      quality: 55,
      scale: 50,
      background: [1, 1, 1],
      target: { amount: 2.5, unit: "MB" },
      embedProfile: true,
    });
    expect(webOptionsOf({ ...draft, fit: false }, 100).target).toBeNull();
  });
  it("writes sizes and times plainly", () => {
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(1500)).toBe("1.5 KB");
    expect(formatBytes(184_000)).toBe("184 KB");
    expect(formatBytes(2_500_000)).toBe("2.50 MB");
    expect(formatBytes(48_000_000)).toBe("48.0 MB");
    expect(formatMillis(120)).toBe("120 ms");
    expect(formatMillis(2400)).toBe("2.4 s");
  });
});
