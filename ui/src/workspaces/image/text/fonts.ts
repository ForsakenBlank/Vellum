import { create } from "zustand";

import type { FontFamily } from "../../../bindings/FontFamily";
import type { FontPreview } from "../../../bindings/FontPreview";
import type { GoogleFont } from "../../../bindings/GoogleFont";
import { ipc } from "../../../lib/ipc";

// the fonts the type tool can use: installed and downloaded families from the engine, the
// google fonts catalogue, and the person's favourites and recent fonts. favourites and
// recents belong to the person, not to a file, so they live in local storage.

const KEY = "vellum.fonts";
const RECENT_MAX = 12;

interface Saved {
  favourites: string[];
  recent: string[];
}

function loadSaved(): Saved {
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(KEY) ?? "null");
    if (raw && typeof raw === "object") {
      const s = raw as Partial<Saved>;
      return {
        favourites: Array.isArray(s.favourites)
          ? s.favourites.filter((f) => typeof f === "string")
          : [],
        recent: Array.isArray(s.recent) ? s.recent.filter((f) => typeof f === "string") : [],
      };
    }
  } catch {
    // storage can be blocked; the lists are only a convenience
  }
  return { favourites: [], recent: [] };
}

interface FontsStore extends Saved {
  families: FontFamily[] | null;
  error: string | null;
  google: GoogleFont[] | null;
  googleError: string | null;
  googleLoading: boolean;
  /** families drawn in their own face, by family and sample text */
  previews: Record<string, FontPreview | null>;
  load: (force?: boolean) => Promise<void>;
  loadGoogle: () => Promise<void>;
  toggleFavourite: (family: string) => void;
  noteRecent: (family: string) => void;
  previewsFor: (families: string[], sample: string) => void;
}

export function previewKey(family: string, sample: string) {
  return `${family}\u0000${sample}`;
}

/** the generic names text layers can use, always offered first */
export const GENERIC_FAMILIES = ["sans-serif", "serif", "monospace"];

let asking = new Set<string>();

export const useFonts = create<FontsStore>()((set, get) => ({
  ...loadSaved(),
  families: null,
  error: null,
  google: null,
  googleError: null,
  googleLoading: false,
  previews: {},
  load: async (force = false) => {
    if (get().families && !force) return;
    try {
      const families = await ipc.imageFonts();
      set({ families, error: null });
    } catch (err) {
      set({ error: String(err) });
    }
  },
  loadGoogle: async () => {
    if (get().google || get().googleLoading) return;
    set({ googleLoading: true, googleError: null });
    try {
      set({ google: await ipc.imageGoogleFonts(), googleLoading: false });
    } catch (err) {
      set({ googleError: String(err), googleLoading: false });
    }
  },
  toggleFavourite: (family) => {
    const favs = get().favourites;
    set({
      favourites: favs.includes(family) ? favs.filter((f) => f !== family) : [...favs, family],
    });
  },
  noteRecent: (family) => {
    set({ recent: [family, ...get().recent.filter((f) => f !== family)].slice(0, RECENT_MAX) });
  },
  previewsFor: (families, sample) => {
    const have = get().previews;
    const wanted = families.filter((f) => {
      const k = previewKey(f, sample);
      return !(k in have) && !asking.has(k);
    });
    if (wanted.length === 0) return;
    for (const f of wanted) asking.add(previewKey(f, sample));
    ipc
      .imageFontPreviews(wanted, sample, 26)
      .then((list) => {
        const next = { ...get().previews };
        for (const f of wanted) next[previewKey(f, sample)] = null;
        for (const p of list) next[previewKey(p.family, sample)] = p;
        set({ previews: next });
      })
      .catch(() => undefined)
      .finally(() => {
        for (const f of wanted) asking.delete(previewKey(f, sample));
      });
  },
}));

useFonts.subscribe((s) => {
  try {
    localStorage.setItem(KEY, JSON.stringify({ favourites: s.favourites, recent: s.recent }));
  } catch {
    // only a convenience
  }
});

/** forgets previews, eg after fonts were downloaded */
export function resetPreviews() {
  asking = new Set();
  useFonts.setState({ previews: {} });
}

/** the style of a family nearest a weight and slant */
export function nearestStyle(family: FontFamily | undefined, weight: number, italic: boolean) {
  const styles = family?.styles ?? [];
  let best = styles[0];
  let bestD = Infinity;
  for (const s of styles) {
    const d = Math.abs(s.weight - weight) + (s.italic === italic ? 0 : 1000);
    if (d < bestD) {
      bestD = d;
      best = s;
    }
  }
  return best ?? { weight, italic, name: "Regular" };
}

/** does a family name match a search, ignoring case and spaces */
export function matchesSearch(name: string, query: string) {
  const q = query.trim().toLowerCase().replace(/\s+/g, "");
  if (!q) return true;
  return name.toLowerCase().replace(/\s+/g, "").includes(q);
}
