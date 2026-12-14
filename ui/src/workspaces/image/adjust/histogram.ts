import { useEffect, useState } from "react";

import type { Histogram } from "../../../bindings/Histogram";
import type { ImageState } from "../../../bindings/ImageState";
import type { LayerState } from "../../../bindings/LayerState";
import { ipc } from "../../../lib/ipc";

/** the bars for a curves or levels channel: "rgb" is the luminosity histogram */
export function channelCounts(h: Histogram | null, channel: string): number[] | undefined {
  if (!h) return undefined;
  switch (channel) {
    case "red":
      return h.red;
    case "green":
      return h.green;
    case "blue":
      return h.blue;
    default:
      return h.luminosity;
  }
}

/** a key that changes when what an adjustment layer sees changes: the layers under it.
 * the layer's own settings stay out of it, so dragging a slider does not redraw the
 * histogram behind it. */
export function belowKey(layers: readonly LayerState[], id: number): string {
  const seen: unknown[] = [];
  const walk = (list: readonly LayerState[]): boolean => {
    for (const l of list) {
      if (l.id === id) return true;
      if (l.group && walk(l.children)) return true;
      seen.push([
        l.id,
        l.visible,
        l.opacity,
        l.fill,
        l.blend,
        l.pixels,
        l.mask,
        l.adjustment,
        l.fillLayer,
      ]);
    }
    return false;
  };
  walk(layers);
  return JSON.stringify(seen);
}

/** the histogram of what is under an adjustment layer, refreshed a moment after the
 * layers below change. null while it loads. */
export function useHistogram(doc: string, state: ImageState, layer: number): Histogram | null {
  const key = belowKey(state.layers, layer);
  const [result, setResult] = useState<{ key: string; histogram: Histogram } | null>(null);
  useEffect(() => {
    let stale = false;
    const timer = window.setTimeout(() => {
      ipc
        .imageHistogram(doc, layer)
        .then((histogram) => {
          if (!stale) setResult({ key, histogram });
        })
        .catch(() => undefined);
    }, 200);
    return () => {
      stale = true;
      window.clearTimeout(timer);
    };
  }, [doc, layer, key]);
  return result?.histogram ?? null;
}
