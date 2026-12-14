import type { Preset } from "../../../bindings/Preset";
import type { Params } from "./controls";

// presets that came with vellum are in the node catalogue and cannot change. the ones a
// person saves live in this window's storage, like the tool options: they are a
// convenience and not part of any document.

const KEY = "vellum.adjustmentPresets";

type Store = Pick<Storage, "getItem" | "setItem">;
type Saved = Record<string, { name: string; params: Params }[]>;

export interface ShownPreset {
  name: string;
  params: Params;
  /** came with vellum, so it cannot be deleted */
  builtIn: boolean;
}

function read(store: Store): Saved {
  try {
    const raw: unknown = JSON.parse(store.getItem(KEY) ?? "{}");
    return raw && typeof raw === "object" && !Array.isArray(raw) ? (raw as Saved) : {};
  } catch {
    return {};
  }
}

function write(store: Store, saved: Saved) {
  try {
    store.setItem(KEY, JSON.stringify(saved));
  } catch {
    // storage can be full or blocked, and presets are a convenience
  }
}

/** the built in presets for an adjustment followed by the ones saved for it */
export function presetsFor(
  kind: string,
  builtIn: readonly Preset[],
  store: Store = localStorage,
): ShownPreset[] {
  const own = builtIn
    .filter((p) => p.kind === kind)
    .map((p) => ({ name: p.name, params: p.params, builtIn: true }));
  const saved = (read(store)[kind] ?? []).map((p) => ({ ...p, builtIn: false }));
  return [...own, ...saved];
}

/** saves the settings under a name, replacing a saved preset of the same name. returns
 * false when the name is empty or belongs to a built in preset. */
export function savePreset(
  kind: string,
  name: string,
  params: Params,
  builtIn: readonly Preset[],
  store: Store = localStorage,
): boolean {
  const clean = name.trim();
  if (!clean || builtIn.some((p) => p.kind === kind && p.name === clean)) return false;
  const saved = read(store);
  const rest = (saved[kind] ?? []).filter((p) => p.name !== clean);
  write(store, { ...saved, [kind]: [...rest, { name: clean, params: structuredClone(params) }] });
  return true;
}

export function deletePreset(kind: string, name: string, store: Store = localStorage) {
  const saved = read(store);
  write(store, { ...saved, [kind]: (saved[kind] ?? []).filter((p) => p.name !== name) });
}
