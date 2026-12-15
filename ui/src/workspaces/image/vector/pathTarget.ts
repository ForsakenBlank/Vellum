import { create } from "zustand";

import type { ImageState } from "../../../bindings/ImageState";
import type { LayerState } from "../../../bindings/LayerState";
import type { ShapeItem } from "../../../bindings/ShapeItem";
import type { ShapeLayer } from "../../../bindings/ShapeLayer";
import type { VectorPath } from "../../../bindings/VectorPath";
import { ipc } from "../../../lib/ipc";
import { findLayer } from "../geometry";
import { prunePath, samePath, translatePath } from "./bezier";
import { shapePath, translateGeometry } from "./shapeGeometry";

// the path the pen and selection tools are working on, and how an edit gets back into the
// document. a path lives in one of three places: the paths panel (saved paths and the
// work path), a layer's vector mask, or a shape layer. the tools edit a plain path and
// this module turns it into the right command. while a command is on its way the edited
// path is shown from here, so the tools never jump back to the old one.

export type PathTarget =
  | { kind: "saved"; id: number; work: boolean }
  | { kind: "mask"; layer: number }
  | { kind: "shape"; layer: number };

export interface Resolved {
  path: VectorPath;
  /** a shape layer's item for each subpath */
  items: number[] | null;
  label: string;
}

export const targetKey = (t: PathTarget | null) =>
  t === null ? "" : t.kind === "saved" ? `saved:${String(t.id)}` : `${t.kind}:${String(t.layer)}`;

export const sameTarget = (a: PathTarget | null, b: PathTarget | null) =>
  targetKey(a) === targetKey(b);

/** a path target as it stands in the document, or null if it is gone */
export function resolveTarget(state: ImageState, t: PathTarget): Resolved | null {
  if (t.kind === "saved") {
    const p = state.paths.find((s) => s.id === t.id);
    return p ? { path: p.path, items: null, label: p.name } : null;
  }
  const layer = findLayer(state.layers, t.layer);
  if (!layer) return null;
  if (t.kind === "mask") {
    return layer.vectorMask
      ? { path: layer.vectorMask.path, items: null, label: `${layer.name} vector mask` }
      : null;
  }
  if (!layer.shape) return null;
  const { path, items } = shapePath(layer.shape);
  return { path, items, label: `${layer.name} shape path` };
}

/** the paths a selection tool can pick up without the paths panel: the active layer's
 * shape and vector mask, and the work path */
export function pickableTargets(state: ImageState): PathTarget[] {
  const out: PathTarget[] = [];
  const active = state.active === null ? undefined : findLayer(state.layers, state.active);
  if (active?.shape) out.push({ kind: "shape", layer: active.id });
  if (active?.vectorMask) out.push({ kind: "mask", layer: active.id });
  for (const p of state.paths) if (p.work) out.push({ kind: "saved", id: p.id, work: true });
  return out;
}

/** a new id for a path, past every one the document has */
export function freshPathId(state: ImageState, also: number[] = []): number {
  return Math.max(0, ...state.paths.map((p) => p.id), ...also) + 1;
}

/** a shape layer with its items rebuilt from an edited path. items whose subpaths did
 * not change keep their live geometry; changed ones become paths; subpaths past the
 * old ones are new items. */
export function shapeFromPath(
  shape: ShapeLayer,
  items: number[],
  before: VectorPath,
  after: VectorPath,
): ShapeLayer {
  const out: ShapeItem[] = [];
  const pick = (p: VectorPath, idx: number[]): VectorPath => ({
    subpaths: idx.map((k) => p.subpaths[k]).filter((s) => s !== undefined),
  });
  // the item's own operation sits on its first subpath, so compare without it
  const withoutOp = (p: VectorPath): VectorPath => ({
    subpaths: p.subpaths.map((s, j) => (j === 0 ? { ...s, op: "combine" } : s)),
  });
  shape.items.forEach((item, i) => {
    const idx = items.flatMap((it, k) => (it === i ? [k] : []));
    const was = pick(before, idx);
    const edited = pick(after, idx);
    const now = prunePath(edited);
    const first = now.subpaths[0];
    // every anchor of the item was deleted
    if (!first) return;
    const op = first.op;
    if (samePath(withoutOp(was), withoutOp(edited), 1e-6)) {
      // untouched, or only its operation changed: it stays live
      out.push(op === item.op ? item : { ...item, op });
      return;
    }
    // moved as a whole: it keeps its live corners and settings
    const a = was.subpaths[0]?.nodes[0]?.at;
    const b = edited.subpaths[0]?.nodes[0]?.at;
    if (a && b) {
      const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
      if (samePath(withoutOp(translatePath(was, dx, dy)), withoutOp(edited), 1e-4)) {
        out.push({ geometry: translateGeometry(item.geometry, dx, dy), op });
        return;
      }
    }
    out.push({ geometry: { type: "path", path: withoutOp(now) }, op });
  });
  for (let k = items.length; k < after.subpaths.length; k++) {
    const s = after.subpaths[k];
    if (s && s.nodes.length > 0) {
      out.push({
        geometry: { type: "path", path: { subpaths: [{ ...s, op: "combine" }] } },
        op: s.op,
      });
    }
  }
  return { ...shape, items: out };
}

interface Session {
  doc: string | null;
  target: PathTarget | null;
  /** subpaths picked with path selection */
  subs: number[];
  /** anchors picked with direct selection, as "subpath:node" */
  anchors: string[];
  /** the subpath the pen is still adding to */
  open: number | null;
  /** curvature pen anchors that are corners, in the open subpath */
  corners: number[];
  /** an edit on its way to the document, shown until the document has it */
  pending: { key: string; path: VectorPath } | null;
  set: (patch: Partial<Omit<Session, "set" | "pick">>) => void;
  /** works on another path: the selection, the open subpath and the pending edit go */
  pick: (doc: string, target: PathTarget | null) => void;
}

export const useVector = create<Session>()((set) => ({
  doc: null,
  target: null,
  subs: [],
  anchors: [],
  open: null,
  corners: [],
  pending: null,
  set: (patch) => {
    set(patch);
  },
  pick: (doc, target) => {
    set((s) =>
      s.doc === doc && sameTarget(s.target, target)
        ? {}
        : { doc, target, subs: [], anchors: [], open: null, corners: [], pending: null },
    );
  },
}));

/** the target's path as the tools should see it: a pending edit, or the document's */
export function currentPath(doc: string, state: ImageState | null): Resolved | null {
  const s = useVector.getState();
  if (s.doc !== doc || !s.target || !state) return null;
  const resolved = resolveTarget(state, s.target);
  if (s.pending?.key === targetKey(s.target)) {
    if (resolved) return { ...resolved, path: s.pending.path };
    // a brand new path the document has not shown yet
    if (s.target.kind === "saved") return { path: s.pending.path, items: null, label: "Work Path" };
  }
  return resolved;
}

/** called with each new document state: drops a pending edit the document now shows, and
 * a target that is gone */
export function syncVector(doc: string, state: ImageState) {
  const s = useVector.getState();
  if (s.doc !== doc || !s.target) return;
  const resolved = resolveTarget(state, s.target);
  if (s.pending && resolved && samePath(resolved.path, s.pending.path)) {
    s.set({ pending: null });
    return;
  }
  if (!resolved && !s.pending) s.pick(doc, null);
}

/** the command that writes `path` into the target */
export function commandFor(
  state: ImageState,
  target: PathTarget,
  path: VectorPath,
  before: Resolved | null,
): { kind: string; params: unknown } | null {
  if (target.kind === "saved") {
    return {
      kind: "image.path.save",
      params: { id: target.id, path: prunePath(path), work: target.work },
    };
  }
  const layer: LayerState | undefined = findLayer(state.layers, target.layer);
  if (!layer) return null;
  if (target.kind === "mask") {
    const mask = layer.vectorMask ?? { path, enabled: true, invert: false };
    return {
      kind: "image.vector_mask.set",
      params: { id: layer.id, mask: { ...mask, path: prunePath(path) } },
    };
  }
  if (!layer.shape || !before?.items) return null;
  return {
    kind: "image.shape.set",
    params: { id: layer.id, shape: shapeFromPath(layer.shape, before.items, before.path, path) },
  };
}

/** writes an edited path into the current target, showing it at once */
export function sendPath(
  doc: string,
  state: ImageState,
  path: VectorPath,
  fail: (err: unknown) => void,
): Promise<void> {
  const s = useVector.getState();
  const target = s.target;
  if (s.doc !== doc || !target) return Promise.resolve();
  const before = currentPath(doc, state);
  const stored = resolveTarget(state, target);
  if (stored && samePath(stored.path, path, 1e-6)) {
    // nothing changed, so no step in the history
    s.set({ pending: null });
    return Promise.resolve();
  }
  const command = commandFor(state, target, path, stored ?? before);
  if (!command) return Promise.resolve();
  const key = targetKey(target);
  s.set({ pending: { key, path } });
  return ipc
    .imageCommand(doc, command.kind, command.params)
    .then(() => undefined)
    .catch((err: unknown) => {
      if (useVector.getState().pending?.key === key) useVector.getState().set({ pending: null });
      fail(err);
    });
}

/** starts a new work path holding `path`, replacing the old work path like photoshop */
export function newWorkPath(
  doc: string,
  state: ImageState,
  path: VectorPath,
  fail: (err: unknown) => void,
): Promise<void> {
  const id = freshPathId(state);
  useVector.getState().pick(doc, { kind: "saved", id, work: true });
  return sendPath(doc, state, path, fail);
}
