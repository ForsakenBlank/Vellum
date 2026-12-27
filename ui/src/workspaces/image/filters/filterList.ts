import type { FilterEntry } from "../../../bindings/FilterEntry";
import type { LayerState } from "../../../bindings/LayerState";
import type { NodeCatalogue } from "../../../bindings/NodeCatalogue";
import type { SmartFilter } from "../../../bindings/SmartFilter";
import { rank } from "../../../lib/fuzzy";
import { type Control, type Params, buildControls } from "../adjust/controls";
import type { Thumb } from "../geometry";

// what the filter gallery lists and how a smart object's filters are laid out. all of it is
// plain data in and out, so it is tested without a window.

/** the order the gallery's categories come in. a category the engine adds later follows. */
const CATEGORY_ORDER = [
  "Blur",
  "Blur Gallery",
  "Sharpen",
  "Noise",
  "Distort",
  "Stylize",
  "Render",
  "Pixelate",
  "Other",
];

/** camera raw has its own dialog, so the gallery leaves it out */
const OWN_DIALOG = new Set(["camera_raw"]);

export function galleryEntries(catalogue: NodeCatalogue | null): FilterEntry[] {
  return (catalogue?.filters ?? []).filter((f) => !OWN_DIALOG.has(f.id));
}

export interface Category {
  name: string;
  count: number;
}

export function categoriesOf(entries: readonly FilterEntry[]): Category[] {
  const counts = new Map<string, number>();
  for (const e of entries) counts.set(e.category, (counts.get(e.category) ?? 0) + 1);
  const rankOf = (name: string) => {
    const at = CATEGORY_ORDER.indexOf(name);
    return at === -1 ? CATEGORY_ORDER.length : at;
  };
  return [...counts.entries()]
    .map(([name, count]) => ({ name, count }))
    .sort((a, b) => rankOf(a.name) - rankOf(b.name) || a.name.localeCompare(b.name));
}

/**
 * what the grid shows. a search looks in every category, best match first; with no search
 * the grid shows one category, or all of them in category order when none is picked.
 */
export function visibleEntries(
  entries: readonly FilterEntry[],
  category: string | null,
  query: string,
): FilterEntry[] {
  if (query.trim()) {
    return rank(query, [...entries], (e) => ({
      title: e.title,
      keywords: `${e.category} ${e.id.replace(/[._]/g, " ")}`,
    })).map((r) => r.item);
  }
  if (category !== null) return entries.filter((e) => e.category === category);
  const order = categoriesOf(entries).map((c) => c.name);
  return entries
    .map((e, at) => ({ e, at }))
    .sort((a, b) => order.indexOf(a.e.category) - order.indexOf(b.e.category) || a.at - b.at)
    .map((x) => x.e);
}

/** every setting the filter has right now: the gallery entry's own values, then the edits */
export function settingsFor(entry: FilterEntry, edits: Params): Params {
  return { ...entry.params, ...edits };
}

/**
 * points the filter has not been given yet, put where the engine would put them: the
 * middle of the layer, and for `end` the middle of its bottom edge. showing the real
 * numbers means the point controls do not claim the top left corner.
 */
export function placePoints(
  controls: readonly Control[],
  params: Params,
  area: { x: number; y: number; w: number; h: number },
): Params {
  const out = { ...params };
  const mid: [number, number] = [area.x + area.w / 2, area.y + area.h / 2];
  for (const c of controls) {
    if (c.kind.type !== "point" || out[c.id]) continue;
    if (c.id === "center" || c.id === "position") out[c.id] = { type: "point", value: mid };
    else if (c.id === "end") out[c.id] = { type: "point", value: [mid[0], area.y + area.h] };
  }
  return out;
}

/** the controls for a filter, built from its render node in the catalogue */
export function controlsFor(catalogue: NodeCatalogue | null, kind: string): Control[] {
  const info = catalogue?.nodes.find((n) => n.id === kind);
  return info ? buildControls(info) : [];
}

/** the entry with this id, if the catalogue has it */
export function entryById(catalogue: NodeCatalogue | null, id: string): FilterEntry | undefined {
  return catalogue?.filters.find((f) => f.id === id);
}

/** a filter's name for lists, falling back to its id when the catalogue has dropped it */
export function filterTitle(catalogue: NodeCatalogue | null, id: string): string {
  // portrait blur needs a depth map, so it is not one of the gallery's filters
  if (id === "depth_blur") return "Portrait blur";
  return entryById(catalogue, id)?.title ?? id;
}

/** only what differs from the entry's own values, so a step in the history says what changed */
export function changedSettings(entry: FilterEntry, edits: Params): Params {
  const out: Params = {};
  for (const [key, value] of Object.entries(edits)) {
    if (JSON.stringify(entry.params[key]) !== JSON.stringify(value)) out[key] = value;
  }
  return out;
}

/** which layers a filter can run on: pixels, text, shapes and smart objects, not groups or
 * adjustments */
export function canFilter(layer: LayerState | undefined): boolean {
  if (!layer || layer.group || layer.adjustment || layer.fillLayer) return false;
  return true;
}

/** the thumbnails the gallery asks for, in batches so the first rows fill in quickly */
export function thumbnailBatches(entries: readonly FilterEntry[], size = 6): FilterEntry[][] {
  const batches: FilterEntry[][] = [];
  for (let at = 0; at < entries.length; at += size) batches.push(entries.slice(at, at + size));
  return batches;
}

/** reads `image_filter_thumbnails`: (u32 width, u32 height, rgba) for each filter asked
 * for, in order. a filter that could not be drawn is 0 by 0 and comes back as null. */
export function parseFilterThumbnails(buffer: ArrayBuffer): (Thumb | null)[] {
  const out: (Thumb | null)[] = [];
  const view = new DataView(buffer);
  let at = 0;
  while (at + 8 <= buffer.byteLength) {
    const width = view.getUint32(at, true);
    const height = view.getUint32(at + 4, true);
    at += 8;
    const len = width * height * 4;
    if (at + len > buffer.byteLength) break;
    out.push(
      len === 0
        ? null
        : { width, height, pixels: new Uint8ClampedArray(buffer.slice(at, at + len)) },
    );
    at += len;
  }
  return out;
}

export interface FilterRow {
  filter: SmartFilter;
  /** where the filter sits in the object's list, first applied first */
  index: number;
}

/** a smart object's filters as the layers panel shows them: the last one applied on top,
 * like photoshop */
export function filterRows(layer: LayerState | undefined): FilterRow[] {
  const filters = layer?.smart?.filters ?? [];
  return filters.map((filter, index) => ({ filter, index })).reverse();
}

/**
 * where a dragged filter lands in the object's list. `from` is its place in the list,
 * `over` the place of the filter it was dropped next to, and `above` says whether it went
 * on that filter's upper half. the panel's top is the end of the list. returns the place to
 * give `image.smart.filter.set`, which counts after the filter has been taken out, or null
 * when nothing would move.
 */
export function dropPosition(from: number, over: number, above: boolean): number | null {
  if (from === over) return null;
  const overAfter = over > from ? over - 1 : over;
  const to = above ? overAfter + 1 : overAfter;
  return to === from ? null : to;
}

/** the percentage a fade slider shows */
export function fadePercent(opacity: number): number {
  return Math.round(Math.min(1, Math.max(0, opacity)) * 100);
}

/** a one line summary for a filter row's tooltip */
export function filterSummary(catalogue: NodeCatalogue | null, filter: SmartFilter): string {
  const parts = [filterTitle(catalogue, filter.entry)];
  if (filter.opacity < 1) parts.push(`${String(fadePercent(filter.opacity))}%`);
  if (filter.blend !== "normal") parts.push(filter.blend);
  if (!filter.visible) parts.push("hidden");
  return parts.join(", ");
}

/** whether the object's filters are showing at all: some on, and not all switched off */
export function filtersShowing(layer: LayerState): boolean {
  const smart = layer.smart;
  return !!smart && smart.filtersVisible && smart.filters.some((f) => f.visible);
}
