import { create } from "zustand";

import type { LayerStyle } from "../../../bindings/LayerStyle";
import type { StylePreset } from "../../../bindings/StylePreset";
import { normalizeStyle } from "./styleModel";

// the copied style (copy and paste layer style) and the styles a person saves. like the
// adjustment presets, saved styles belong to the person and live in this window's storage,
// not in any document. the copied style only lives as long as the window.

interface ClipboardStore {
  copied: LayerStyle | null;
  copy: (style: LayerStyle) => void;
}

export const useStyleClipboard = create<ClipboardStore>((set) => ({
  copied: null,
  copy: (style) => {
    set({ copied: structuredClone(style) });
  },
}));

const KEY = "vellum.layerStyles";

type Store = Pick<Storage, "getItem" | "setItem">;

export interface ShownStyle {
  name: string;
  style: LayerStyle;
  /** came with vellum, so it cannot be deleted */
  builtIn: boolean;
}

function read(store: Store): StylePreset[] {
  try {
    const raw: unknown = JSON.parse(store.getItem(KEY) ?? "[]");
    if (!Array.isArray(raw)) return [];
    return raw
      .filter(
        (p): p is { name: string; style: Partial<LayerStyle> } =>
          !!p && typeof p === "object" && typeof (p as { name?: unknown }).name === "string",
      )
      .map((p) => ({ name: p.name, style: normalizeStyle(p.style) }));
  } catch {
    return [];
  }
}

function write(store: Store, saved: StylePreset[]) {
  try {
    store.setItem(KEY, JSON.stringify(saved));
  } catch {
    // storage can be full or blocked, and saved styles are a convenience
  }
}

/** the built in styles followed by the ones saved here */
export function stylesList(
  builtIn: readonly StylePreset[],
  store: Store = localStorage,
): ShownStyle[] {
  return [
    ...builtIn.map((p) => ({ name: p.name, style: normalizeStyle(p.style), builtIn: true })),
    ...read(store).map((p) => ({ ...p, builtIn: false })),
  ];
}

/** saves a style under a name, replacing a saved one of the same name. false when the name
 * is empty or belongs to a built in style. */
export function saveStyle(
  name: string,
  style: LayerStyle,
  builtIn: readonly StylePreset[],
  store: Store = localStorage,
): boolean {
  const clean = name.trim();
  if (!clean || builtIn.some((p) => p.name === clean)) return false;
  const rest = read(store).filter((p) => p.name !== clean);
  write(store, [...rest, { name: clean, style: structuredClone(style) }]);
  return true;
}

export function deleteStyle(name: string, store: Store = localStorage) {
  write(
    store,
    read(store).filter((p) => p.name !== name),
  );
}
