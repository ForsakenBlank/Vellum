import type { Combine } from "../../../bindings/Combine";
import type { ImageState } from "../../../bindings/ImageState";
import type { PathOp } from "../../../bindings/PathOp";
import type { VectorPath } from "../../../bindings/VectorPath";
import { ipc } from "../../../lib/ipc";
import { useUi } from "../../../state/ui";
import { findLayer } from "../geometry";
import { useImageTools } from "../store";
import { clonePath, pathFromLoops } from "./bezier";
import { strokeOf, shapeName } from "./shapeTool";
import {
  currentPath,
  freshPathId,
  newWorkPath,
  resolveTarget,
  sendPath,
  useVector,
} from "./pathTarget";

// what the paths panel, the pen's options and the menus do with a path: make a
// selection, fill and stroke it, turn it into a shape layer or a vector mask, save the
// work path, and set how subpaths combine. each is one command, so one undo step.

type Fail = (err: unknown) => void;

function info(title: string, body: string) {
  useUi.getState().toast({ level: "info", title, body });
}

/** the path these act on: the one the tools picked, or else the work path */
export function actionPath(doc: string, state: ImageState): VectorPath | null {
  const cur = currentPath(doc, state);
  if (cur && cur.path.subpaths.some((s) => s.nodes.length > 0)) return cur.path;
  const work = state.paths.find((p) => p.work);
  return work && work.path.subpaths.length > 0 ? work.path : null;
}

function needPath(doc: string, state: ImageState, what: string): VectorPath | null {
  const path = actionPath(doc, state);
  if (!path)
    info("No path", `Draw a path with the pen or pick one in the paths panel, then ${what}.`);
  return path;
}

const run = (doc: string, kind: string, params: unknown, fail: Fail) =>
  ipc.imageCommand(doc, kind, params).catch(fail);

export function makeSelection(doc: string, state: ImageState, mode: Combine, fail: Fail) {
  const path = needPath(doc, state, "make a selection from it");
  if (path) void run(doc, "image.path.select", { path, mode, feather: 0 }, fail);
}

export function fillPath(doc: string, state: ImageState, fail: Fail) {
  const path = needPath(doc, state, "fill it");
  const color = useImageTools.getState().foreground;
  if (path) void run(doc, "image.path.fill", { path, color, opacity: 1 }, fail);
}

export function strokePath(doc: string, state: ImageState, fail: Fail) {
  const path = needPath(doc, state, "stroke it");
  if (!path) return;
  const t = useImageTools.getState();
  const settings = {
    ...t.brush,
    tool: t.brushKind === "pencil" ? "pencil" : "brush",
    color: t.foreground,
    background: t.background,
    seed: Math.floor(Math.random() * 1e9),
  };
  void run(doc, "image.path.stroke", { path, settings }, fail);
}

/** a new shape layer with the path as its outline, in the shape tool's fill and stroke */
export function makeShape(doc: string, state: ImageState, fail: Fail) {
  const path = needPath(doc, state, "turn it into a shape");
  if (!path) return;
  const o = useImageTools.getState().shape;
  const shape = {
    items: [{ geometry: { type: "path", path: clonePath(path) }, op: "combine" }],
    // a path with nothing closed in it only shows as a line
    fill: path.subpaths.some((s) => s.closed) ? (o.fill ?? [0, 0, 0, 1]) : null,
    stroke:
      strokeOf(o) ??
      (path.subpaths.some((s) => s.closed)
        ? null
        : { color: [0, 0, 0, 1], width: o.strokeWidth, align: "center", dash: [] }),
  };
  void run(
    doc,
    "image.shape.add",
    { shape, name: shapeName(state, { ...o, kind: "custom", custom: "Shape" }) },
    fail,
  );
}

/** a vector mask on the active layer from the path, or one that shows everything */
export function makeVectorMask(doc: string, state: ImageState, fail: Fail) {
  const layer = state.active === null ? undefined : findLayer(state.layers, state.active);
  if (!layer) {
    info("Pick a layer", "A vector mask hides part of one layer. Pick the layer first.");
    return;
  }
  if (layer.vectorMask) {
    info(
      "Already masked",
      `${layer.name} has a vector mask. Edit it with the pen or direct selection.`,
    );
    return;
  }
  const path: VectorPath = actionPath(doc, state) ?? {
    subpaths: [
      {
        nodes: [
          [0, 0],
          [state.width, 0],
          [state.width, state.height],
          [0, state.height],
        ].map((p) => ({
          at: p as [number, number],
          handleIn: p as [number, number],
          handleOut: p as [number, number],
          smooth: false,
        })),
        closed: true,
        op: "combine",
      },
    ],
  };
  void run(
    doc,
    "image.vector_mask.set",
    { id: layer.id, mask: { path: clonePath(path), enabled: true, invert: false } },
    fail,
  ).then(() => {
    useVector.getState().pick(doc, { kind: "mask", layer: layer.id });
  });
}

/** keeps the work path as an ordinary saved path */
export function saveWorkPath(doc: string, state: ImageState, fail: Fail) {
  const work = state.paths.find((p) => p.work);
  if (!work) {
    info("No work path", "The pen draws a work path. Draw one, then save it.");
    return;
  }
  const s = useVector.getState();
  void run(doc, "image.path.save", { id: work.id, path: work.path, work: false }, fail).then(() => {
    if (s.target?.kind === "saved" && s.target.id === work.id) {
      s.set({ target: { kind: "saved", id: work.id, work: false } });
    }
  });
}

export function newPath(doc: string, state: ImageState, fail: Fail) {
  const id = freshPathId(state);
  void run(doc, "image.path.save", { id, path: { subpaths: [] }, work: false }, fail).then(() => {
    useVector.getState().pick(doc, { kind: "saved", id, work: false });
  });
}

export function deletePath(doc: string, id: number, fail: Fail) {
  const s = useVector.getState();
  if (s.target?.kind === "saved" && s.target.id === id) s.pick(doc, null);
  void run(doc, "image.path.remove", { id }, fail);
}

export function renamePath(doc: string, state: ImageState, id: number, name: string, fail: Fail) {
  const p = state.paths.find((s) => s.id === id);
  if (p) void run(doc, "image.path.save", { id, name, path: p.path, work: false }, fail);
}

/** sets how the picked subpaths (or the last one) meet the ones before them */
export function setPathOp(doc: string, state: ImageState, op: PathOp, fail: Fail) {
  const cur = currentPath(doc, state);
  if (!cur || cur.path.subpaths.length === 0) {
    info("No path", "Pick a path, or subpaths of it with path selection, then combine them.");
    return;
  }
  const s = useVector.getState();
  const picked = new Set(s.subs.length > 0 ? s.subs : [cur.path.subpaths.length - 1]);
  // a shape layer's item takes its operation from its first subpath
  const items = s.target?.kind === "shape" ? cur.items : null;
  const leads = items ? new Set([...picked].map((i) => items.indexOf(items[i] ?? -1))) : picked;
  const path = clonePath(cur.path);
  path.subpaths.forEach((sub, i) => {
    if (leads.has(i)) sub.op = op;
  });
  void sendPath(doc, state, path, fail);
}

/** a new work path that follows the selection's edge */
export function workPathFromSelection(doc: string, state: ImageState, fail: Fail) {
  if (!state.selection) {
    info("Nothing is selected", "Select something first, then make a work path from its edge.");
    return;
  }
  ipc
    .imageOutline(doc, 0)
    .then((loops) => {
      const path = pathFromLoops(loops, 1);
      if (path.subpaths.length === 0) return;
      return newWorkPath(doc, state, path, fail);
    })
    .catch(fail);
}

/** true if the target still names something, for greying out the panel's buttons */
export function hasTarget(doc: string, state: ImageState): boolean {
  const s = useVector.getState();
  return s.doc === doc && s.target !== null && resolveTarget(state, s.target) !== null;
}
