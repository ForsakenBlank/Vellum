import { create } from "zustand";

import type { CutoutQuality } from "../../../bindings/CutoutQuality";
import type { CutoutView } from "../../../bindings/CutoutView";

/** how the person likes the mode set up. kept in this window, like the tool options. */
interface CutoutOptions {
  view: CutoutView;
  /** the flat colour behind the subject in the colour view */
  viewColor: [number, number, number];
  keep: boolean;
  /** paint with a brush, or click whole objects */
  touch: "brush" | "objects";
  /** none until a brush size was picked, so the first one can suit the picture */
  size: number | null;
  hardness: number;
  quality: CutoutQuality;
}

const KEY = "vellum.cutout";

const defaults: CutoutOptions = {
  view: "overlay",
  viewColor: [0.1, 0.65, 0.35],
  keep: true,
  touch: "brush",
  size: null,
  hardness: 0.8,
  quality: "best",
};

function load(): CutoutOptions {
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(KEY) ?? "null");
    if (raw && typeof raw === "object") return { ...defaults, ...(raw as Partial<CutoutOptions>) };
  } catch {
    // storage can be blocked or hold something old; the defaults are fine
  }
  return defaults;
}

interface Store extends CutoutOptions {
  /** documents that should open the mode as soon as their picture is there, eg a photo
   * dropped on the remove background card */
  wanted: string[];
  set: (patch: Partial<CutoutOptions>) => void;
  want: (docs: string[]) => void;
  /** the mode opened, or the document cannot use it */
  answered: (doc: string) => void;
}

export const useCutout = create<Store>()((set) => ({
  ...load(),
  wanted: [],
  set: (patch) => {
    set(patch);
  },
  want: (docs) => {
    set((s) => ({ wanted: [...new Set([...s.wanted, ...docs])] }));
  },
  answered: (doc) => {
    set((s) => ({ wanted: s.wanted.filter((d) => d !== doc) }));
  },
}));

useCutout.subscribe((s) => {
  const kept: CutoutOptions = {
    view: s.view,
    viewColor: s.viewColor,
    keep: s.keep,
    touch: s.touch,
    size: s.size,
    hardness: s.hardness,
    quality: s.quality,
  };
  try {
    localStorage.setItem(KEY, JSON.stringify(kept));
  } catch {
    // the options are only a convenience
  }
});
