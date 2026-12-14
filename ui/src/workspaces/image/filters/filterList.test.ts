import { describe, expect, it } from "vitest";

import catalogueJson from "../../../../e2e/fixtures/catalogue.json";
import type { FilterEntry } from "../../../bindings/FilterEntry";
import type { LayerState } from "../../../bindings/LayerState";
import type { NodeCatalogue } from "../../../bindings/NodeCatalogue";
import type { SmartFilter } from "../../../bindings/SmartFilter";
import {
  canFilter,
  categoriesOf,
  changedSettings,
  controlsFor,
  dropPosition,
  entryById,
  fadePercent,
  filterRows,
  filterSummary,
  filterTitle,
  filtersShowing,
  galleryEntries,
  parseFilterThumbnails,
  placePoints,
  settingsFor,
  thumbnailBatches,
  visibleEntries,
} from "./filterList";

const catalogue = catalogueJson as unknown as NodeCatalogue;
const entries = galleryEntries(catalogue);

const entry = (id: string): FilterEntry => {
  const found = entryById(catalogue, id);
  if (!found) throw new Error(`the catalogue has no ${id}`);
  return found;
};

const filter = (id: number, extra: Partial<SmartFilter> = {}): SmartFilter => ({
  id,
  entry: "blur.gaussian",
  kind: "effect.gaussian_blur",
  params: {},
  visible: true,
  opacity: 1,
  blend: "normal",
  ...extra,
});

const layer = (extra: Partial<LayerState> = {}): LayerState =>
  ({
    id: 1,
    name: "Layer",
    group: false,
    adjustment: null,
    fillLayer: null,
    smart: null,
    ...extra,
  }) as LayerState;

const smartLayer = (filters: SmartFilter[], visible = true): LayerState =>
  layer({
    smart: {
      source: { id: 1 },
      width: 10,
      height: 10,
      transform: [1, 0, 0, 1, 0, 0],
      linked: null,
      filters,
      filtersVisible: visible,
      filterMask: null,
      nextFilter: filters.length + 1,
    } as unknown as LayerState["smart"],
  });

describe("the gallery's filter list", () => {
  it("leaves camera raw to its own dialog and keeps everything else", () => {
    expect(entries.some((e) => e.id === "camera_raw")).toBe(false);
    expect(entries.length).toBe(catalogue.filters.length - 1);
  });

  it("lists categories in the gallery's order with how many filters each has", () => {
    const cats = categoriesOf(entries);
    const names = cats.map((c) => c.name);
    expect(names.indexOf("Blur")).toBeLessThan(names.indexOf("Sharpen"));
    expect(names.indexOf("Sharpen")).toBeLessThan(names.indexOf("Distort"));
    expect(names.at(-1)).toBe("Other");
    expect(cats.reduce((n, c) => n + c.count, 0)).toBe(entries.length);
    expect(cats.find((c) => c.name === "Blur")?.count).toBe(
      entries.filter((e) => e.category === "Blur").length,
    );
  });

  it("puts a category the engine adds later after the known ones, alphabetically", () => {
    const extra: FilterEntry[] = [
      { id: "z.one", title: "One", category: "Zebra", kind: "effect.invert", params: {} },
      { id: "a.one", title: "Two", category: "Apple", kind: "effect.invert", params: {} },
      ...entries,
    ];
    const names = categoriesOf(extra).map((c) => c.name);
    expect(names.slice(-2)).toEqual(["Apple", "Zebra"]);
  });

  it("shows one category, or every filter grouped by category", () => {
    const blur = visibleEntries(entries, "Blur", "");
    expect(blur.length).toBeGreaterThan(0);
    expect(blur.every((e) => e.category === "Blur")).toBe(true);

    const all = visibleEntries(entries, null, "");
    expect(all).toHaveLength(entries.length);
    const order = categoriesOf(entries).map((c) => c.name);
    const seen = all.map((e) => order.indexOf(e.category));
    expect(seen).toEqual([...seen].sort((a, b) => a - b));
  });

  it("searches every category and ranks the best title first", () => {
    const hits = visibleEntries(entries, "Blur", "wave");
    expect(hits[0]?.id).toBe("distort.wave");
    // the picked category does not hide a match elsewhere
    expect(hits.some((e) => e.category !== "Blur")).toBe(true);
  });

  it("finds a filter by its category or a fuzzy fragment", () => {
    expect(visibleEntries(entries, null, "stylize").every((e) => e.category === "Stylize")).toBe(
      true,
    );
    expect(visibleEntries(entries, null, "gblur")[0]?.id).toBe("blur.gaussian");
    expect(visibleEntries(entries, null, "no such filter anywhere")).toEqual([]);
  });

  it("a blank search shows the category again", () => {
    expect(visibleEntries(entries, "Noise", "   ")).toEqual(visibleEntries(entries, "Noise", ""));
  });
});

describe("a filter's settings", () => {
  it("starts from the entry's own values and lets edits win", () => {
    const e = entry("gallery.spin");
    const base = settingsFor(e, {});
    expect(Object.keys(base)).toEqual(Object.keys(e.params));
    const edited = settingsFor(e, { amount: { type: "float", value: 9 } });
    expect(edited.amount).toEqual({ type: "float", value: 9 });
    expect(edited.mode).toEqual(e.params.mode);
  });

  it("keeps only what differs from the entry when applying", () => {
    const e = entry("gallery.spin");
    const same = e.params.mode;
    if (!same) throw new Error("spin blur should set a mode");
    const changed = changedSettings(e, {
      mode: same,
      amount: { type: "float", value: 7 },
    });
    expect(Object.keys(changed)).toEqual(["amount"]);
  });

  it("builds controls from the filter's render node, so new filters need no new ui", () => {
    for (const e of entries) {
      const controls = controlsFor(catalogue, e.kind);
      const info = catalogue.nodes.find((n) => n.id === e.kind);
      expect(info, e.id).toBeDefined();
      expect(controls.map((c) => c.id)).toEqual(
        (info?.params ?? []).filter((p) => !p.hidden).map((p) => p.id),
      );
    }
    expect(controlsFor(catalogue, "effect.not_a_node")).toEqual([]);
    expect(controlsFor(null, "effect.gaussian_blur")).toEqual([]);
  });

  it("puts points the filter was not given in the middle of the layer, like the engine", () => {
    const area = { x: 10, y: 20, w: 100, h: 40 };
    const iris = controlsFor(catalogue, "effect.focus_blur");
    const placed = placePoints(iris, {}, area);
    expect(placed.center).toEqual({ type: "point", value: [60, 40] });
    expect(placed.end).toEqual({ type: "point", value: [60, 60] });
    // a point somebody set is left alone
    const kept = placePoints(iris, { center: { type: "point", value: [1, 2] } }, area);
    expect(kept.center).toEqual({ type: "point", value: [1, 2] });
    // filters without points gain nothing
    expect(placePoints(controlsFor(catalogue, "effect.gaussian_blur"), {}, area)).toEqual({});
    const flare = placePoints(controlsFor(catalogue, "effect.lens_flare"), {}, area);
    expect(flare.position).toEqual({ type: "point", value: [60, 40] });
  });

  it("names filters from the catalogue and falls back to the id", () => {
    expect(filterTitle(catalogue, "blur.gaussian")).toBe("Gaussian Blur");
    expect(filterTitle(catalogue, "gone.filter")).toBe("gone.filter");
    expect(filterTitle(null, "blur.gaussian")).toBe("blur.gaussian");
  });

  it("runs on layers with pixels, not groups, fills or adjustments", () => {
    expect(canFilter(layer())).toBe(true);
    expect(canFilter(smartLayer([]))).toBe(true);
    expect(canFilter(layer({ group: true }))).toBe(false);
    expect(canFilter(layer({ adjustment: {} as LayerState["adjustment"] }))).toBe(false);
    expect(canFilter(layer({ fillLayer: {} as LayerState["fillLayer"] }))).toBe(false);
    expect(canFilter(undefined)).toBe(false);
  });
});

describe("thumbnails", () => {
  it("asks in batches so the first rows fill in first", () => {
    const batches = thumbnailBatches(entries, 6);
    expect(batches.flat()).toEqual(entries);
    expect(batches.slice(0, -1).every((b) => b.length === 6)).toBe(true);
    expect(thumbnailBatches([], 6)).toEqual([]);
  });

  const blob = (parts: [number, number][]): ArrayBuffer => {
    const size = parts.reduce((n, [w, h]) => n + 8 + w * h * 4, 0);
    const buffer = new ArrayBuffer(size);
    const view = new DataView(buffer);
    let at = 0;
    parts.forEach(([w, h], i) => {
      view.setUint32(at, w, true);
      view.setUint32(at + 4, h, true);
      at += 8;
      new Uint8Array(buffer, at, w * h * 4).fill(i + 1);
      at += w * h * 4;
    });
    return buffer;
  };

  it("reads every picture in order", () => {
    const thumbs = parseFilterThumbnails(
      blob([
        [2, 1],
        [1, 2],
      ]),
    );
    expect(thumbs).toHaveLength(2);
    expect(thumbs[0]).toMatchObject({ width: 2, height: 1 });
    expect(thumbs[0]?.pixels).toHaveLength(8);
    expect(thumbs[0]?.pixels[0]).toBe(1);
    expect(thumbs[1]?.pixels[0]).toBe(2);
  });

  it("keeps the place of a filter that could not be drawn", () => {
    const thumbs = parseFilterThumbnails(
      blob([
        [0, 0],
        [1, 1],
      ]),
    );
    expect(thumbs).toHaveLength(2);
    expect(thumbs[0]).toBeNull();
    expect(thumbs[1]).not.toBeNull();
  });

  it("stops at a picture that was cut short", () => {
    const whole = blob([[2, 2]]);
    expect(parseFilterThumbnails(whole.slice(0, whole.byteLength - 4))).toEqual([]);
    expect(parseFilterThumbnails(new ArrayBuffer(0))).toEqual([]);
  });
});

describe("a smart object's filters", () => {
  it("lists the last filter applied on top, keeping each one's place", () => {
    const rows = filterRows(smartLayer([filter(1), filter(2), filter(3)]));
    expect(rows.map((r) => r.filter.id)).toEqual([3, 2, 1]);
    expect(rows.map((r) => r.index)).toEqual([2, 1, 0]);
    expect(filterRows(layer())).toEqual([]);
    expect(filterRows(undefined)).toEqual([]);
  });

  it("works out where a dragged filter lands", () => {
    // list: A B C D, so the panel shows D C B A from the top
    // A dropped on the upper half of D goes to the end
    expect(dropPosition(0, 3, true)).toBe(3);
    // D dropped on the lower half of A goes first
    expect(dropPosition(3, 0, false)).toBe(0);
    // A dropped below C lands between B and C once A is out of the list
    expect(dropPosition(0, 2, false)).toBe(1);
    // C dropped above A (the upper half) goes just after A
    expect(dropPosition(2, 0, true)).toBe(1);
  });

  it("does nothing when the filter would stay where it is", () => {
    expect(dropPosition(1, 1, true)).toBeNull();
    // B dropped on the upper half of A is straight after A, where it already is
    expect(dropPosition(1, 0, true)).toBeNull();
    // B dropped on the lower half of C is straight before C, where it already is
    expect(dropPosition(1, 2, false)).toBeNull();
  });

  it("moves each filter to the place the drag shows, for every pair", () => {
    const letters = ["A", "B", "C", "D"];
    for (let from = 0; from < letters.length; from++) {
      for (let over = 0; over < letters.length; over++) {
        for (const above of [true, false]) {
          const to = dropPosition(from, over, above);
          if (to === null) continue;
          const list = [...letters];
          const [moved] = list.splice(from, 1);
          list.splice(to, 0, moved ?? "");
          const at = list.indexOf(letters[over] ?? "");
          const placed = list.indexOf(letters[from] ?? "");
          // above means later in the list, as the panel's top is the list's end
          expect(placed - at, `${String(from)} over ${String(over)} above ${String(above)}`).toBe(
            above ? 1 : -1,
          );
        }
      }
    }
  });

  it("rounds fades to whole percents and clamps them", () => {
    expect(fadePercent(0.456)).toBe(46);
    expect(fadePercent(-1)).toBe(0);
    expect(fadePercent(2)).toBe(100);
  });

  it("summarises a filter for its tooltip", () => {
    expect(filterSummary(catalogue, filter(1))).toBe("Gaussian Blur");
    expect(
      filterSummary(catalogue, filter(1, { opacity: 0.5, blend: "multiply", visible: false })),
    ).toBe("Gaussian Blur, 50%, multiply, hidden");
  });

  it("knows whether any filter is showing", () => {
    expect(filtersShowing(smartLayer([filter(1)]))).toBe(true);
    expect(filtersShowing(smartLayer([filter(1, { visible: false })]))).toBe(false);
    expect(filtersShowing(smartLayer([filter(1)], false))).toBe(false);
    expect(filtersShowing(smartLayer([]))).toBe(false);
    expect(filtersShowing(layer())).toBe(false);
  });
});
