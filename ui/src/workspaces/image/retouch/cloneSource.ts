import { create } from "zustand";

// where clone stamp and the healing brush copy from. alt click sets a source point; the
// first stroke after that fixes an offset from where it starts to the point. when the
// stroke is aligned the offset is kept for the strokes after it, otherwise every stroke
// starts again from the point, like photoshop. all of it is per document and none of it is
// saved, since it only matters while the tool is in use.

export type Pt = [number, number];

export interface Source {
  /** the alt clicked point */
  point: Pt | null;
  /** from a dab to what it copies, once a stroke has begun */
  offset: Pt | null;
}

export const noSource: Source = { point: null, offset: null };

export function withPoint(point: Pt): Source {
  return { point, offset: null };
}

/** the offset a stroke starting at `start` copies with, and the source to remember after it */
export function beginStroke(
  source: Source,
  start: Pt,
  aligned: boolean,
): { offset: Pt; next: Source } | null {
  if (aligned && source.offset) return { offset: source.offset, next: source };
  if (!source.point) return null;
  const offset: Pt = [source.point[0] - start[0], source.point[1] - start[1]];
  return { offset, next: { point: source.point, offset: aligned ? offset : null } };
}

/** where the brush is reading from, with the brush at `at`. null before a source is set. */
export function sourceAt(source: Source, at: Pt): Pt | null {
  if (source.offset) return [at[0] + source.offset[0], at[1] + source.offset[1]];
  return source.point;
}

interface Store {
  byDoc: Record<string, Source>;
  set: (doc: string, source: Source) => void;
  /** keeps the source point, but the next stroke works out its offset again */
  unalign: (doc: string) => void;
}

export const useCloneSource = create<Store>()((set) => ({
  byDoc: {},
  set: (doc, source) => {
    set((s) => ({ byDoc: { ...s.byDoc, [doc]: source } }));
  },
  unalign: (doc) => {
    set((s) => {
      const known = s.byDoc[doc];
      return known ? { byDoc: { ...s.byDoc, [doc]: { point: known.point, offset: null } } } : s;
    });
  },
}));

export function sourceOf(doc: string): Source {
  return useCloneSource.getState().byDoc[doc] ?? noSource;
}
