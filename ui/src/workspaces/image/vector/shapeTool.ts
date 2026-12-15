import type { Geometry } from "../../../bindings/Geometry";
import type { ImageState } from "../../../bindings/ImageState";
import type { LayerState } from "../../../bindings/LayerState";
import type { PathOp } from "../../../bindings/PathOp";
import type { ShapeLayer } from "../../../bindings/ShapeLayer";
import type { ShapeStroke } from "../../../bindings/ShapeStroke";
import type { ViewportTool } from "../../../components/viewport/tool";
import { ipc } from "../../../lib/ipc";
import { findLayer } from "../geometry";
import type { DashStyle, ShapeOptions } from "../store";
import { type Pt, type ToolEnv, latest } from "../toolKit";
import { dist } from "./bezier";
import { knob, outline } from "./overlay";
import { currentPath, newWorkPath, sendPath, useVector } from "./pathTarget";
import {
  type ShapeDraw,
  cornerHandles,
  dragGeometry,
  geometryPath,
  radiusFromHandle,
  shapePath,
} from "./shapeGeometry";

// the rectangle, ellipse, polygon, line and custom shape tools (u, shift u). a drag
// draws an outline and letting go adds a shape layer, or adds the shape to the current
// path in path mode. shift and alt pressed before the drag add to or take away from the
// current shape layer; during the drag shift keeps it square (or a line at 45 degrees)
// and alt grows it from the middle, like photoshop. a rectangle's corners are live:
// knobs inside each corner round all four, or one with alt.

/** dash and gap lengths in stroke widths for each dash style */
export const DASHES: Record<DashStyle, number[]> = {
  solid: [],
  dashed: [4, 2],
  dotted: [1, 1.5],
};

export function dashStyle(dash: readonly number[]): DashStyle {
  if (dash.length === 0) return "solid";
  return dash[0] !== undefined && dash[0] <= 1 ? "dotted" : "dashed";
}

export function strokeOf(o: ShapeOptions): ShapeStroke | null {
  return o.stroke
    ? { color: o.stroke, width: o.strokeWidth, align: o.align, dash: DASHES[o.dash] }
    : null;
}

export function drawOf(o: ShapeOptions): ShapeDraw {
  return {
    kind: o.kind,
    radius: o.radius,
    sides: o.sides,
    star: o.star ? o.inset : 1,
    weight: o.weight,
    arrowStart: o.arrowStart,
    arrowEnd: o.arrowEnd,
    custom: o.custom,
  };
}

const NAMES: Record<ShapeOptions["kind"], string> = {
  rect: "Rectangle",
  ellipse: "Ellipse",
  polygon: "Polygon",
  line: "Line",
  custom: "Shape",
};

/** a name for a new shape layer, numbered like photoshop's "Rectangle 1" */
export function shapeName(state: ImageState, o: ShapeOptions): string {
  const base =
    o.kind === "custom" ? o.custom : o.kind === "polygon" && o.star ? "Star" : NAMES[o.kind];
  const taken = new Set<string>();
  const walk = (list: LayerState[]) => {
    for (const l of list) {
      taken.add(l.name);
      walk(l.children);
    }
  };
  walk(state.layers);
  let n = 1;
  while (taken.has(`${base} ${String(n)}`)) n++;
  return `${base} ${String(n)}`;
}

/** which operation shift and alt ask for at the press, like the marquee's add and take away */
export function opFor(shift: boolean, alt: boolean): PathOp | null {
  if (shift && alt) return "intersect";
  if (shift) return "combine";
  if (alt) return "subtract";
  return null;
}

/** the active layer, if it is a shape layer */
export function activeShape(state: ImageState | null): (LayerState & { shape: ShapeLayer }) | null {
  if (!state || state.active === null) return null;
  const l = findLayer(state.layers, state.active);
  return l?.shape ? (l as LayerState & { shape: ShapeLayer }) : null;
}

type Drag =
  | {
      kind: "draw";
      doc: string;
      start: Pt;
      end: Pt;
      /** the operation the press picked, which turns off shift and alt shaping */
      pressOp: PathOp | null;
      shift: boolean;
      alt: boolean;
    }
  | {
      kind: "corner";
      doc: string;
      layer: number;
      item: number;
      corner: number;
      shape: ShapeLayer;
      radii: [number, number, number, number];
    };

// the drag lives outside the tool, since the window builds a new tool each time the
// document changes and a corner drag changes the document as it goes
let drag: Drag | null = null;
let hover: { item: number; corner: number } | null = null;

const sendShape = latest((cmd: { doc: string; params: unknown; fail: (e: unknown) => void }) =>
  ipc.imageCommand(cmd.doc, "image.shape.set", cmd.params).catch(cmd.fail),
);

function corners(state: ImageState | null, zoom: number) {
  const layer = activeShape(state);
  if (!layer) return [];
  const out: { item: number; corner: number; at: Pt }[] = [];
  layer.shape.items.forEach((it, item) => {
    if (it.geometry.type !== "rect") return;
    cornerHandles(it.geometry, 8 / zoom).forEach((at, corner) => {
      out.push({ item, corner, at });
    });
  });
  return out;
}

function geometryOf(d: Extract<Drag, { kind: "draw" }>, o: ShapeOptions): Geometry | null {
  const shaping = d.pressOp === null;
  return dragGeometry(drawOf(o), d.start, d.end, shaping && d.shift, shaping && d.alt);
}

export function shapeTool(env: ToolEnv): ViewportTool {
  const o = env.tools.shape;
  const finish = (d: Extract<Drag, { kind: "draw" }>) => {
    const g = geometryOf(d, o);
    const state = env.state;
    if (!g || !state) return;
    const chosen: PathOp | null = d.pressOp ?? (o.op === "new" ? null : o.op);
    if (o.mode === "path") {
      const sub = geometryPath(g).subpaths;
      const first = sub[0];
      if (first) sub[0] = { ...first, op: chosen ?? "combine" };
      const cur = currentPath(env.doc, state);
      const target = useVector.getState().target;
      if (cur && target && target.kind !== "shape") {
        void sendPath(env.doc, state, { subpaths: [...cur.path.subpaths, ...sub] }, env.fail);
      } else {
        void newWorkPath(env.doc, state, { subpaths: sub }, env.fail);
      }
      return;
    }
    const layer = activeShape(state);
    if (layer && chosen) {
      const shape: ShapeLayer = {
        ...layer.shape,
        items: [...layer.shape.items, { geometry: g, op: chosen }],
      };
      ipc.imageCommand(env.doc, "image.shape.set", { id: layer.id, shape }).catch(env.fail);
      return;
    }
    const shape: ShapeLayer = {
      items: [{ geometry: g, op: "combine" }],
      fill: o.fill,
      stroke: strokeOf(o),
    };
    ipc
      .imageCommand(env.doc, "image.shape.add", { shape, name: shapeName(state, o) })
      .catch(env.fail);
  };
  return {
    cursor: "crosshair",
    down: (event, cx) => {
      if (event.button !== 0) return false;
      const p = cx.toDoc(event.clientX, event.clientY);
      const zoom = cx.camera().zoom;
      const knobAt = corners(env.state, zoom).find((k) => dist(k.at, p) <= 6 / zoom);
      const layer = activeShape(env.state);
      if (knobAt && layer && o.mode === "shape") {
        const g = layer.shape.items[knobAt.item]?.geometry;
        if (g?.type === "rect") {
          drag = {
            kind: "corner",
            doc: env.doc,
            layer: layer.id,
            item: knobAt.item,
            corner: knobAt.corner,
            shape: layer.shape,
            radii: [...g.radii],
          };
          return true;
        }
      }
      const start = env.snap.point(p, cx, event);
      // a modifier only picks an operation when there is something to add it to
      const canAdd = o.mode === "path" ? useVector.getState().target !== null : layer !== null;
      drag = {
        kind: "draw",
        doc: env.doc,
        start,
        end: start,
        pressOp: canAdd ? opFor(event.shiftKey, event.altKey) : null,
        shift: false,
        alt: false,
      };
      return true;
    },
    move: (event, cx) => {
      const p = cx.toDoc(event.clientX, event.clientY);
      if (!drag || drag.doc !== env.doc) {
        const zoom = cx.camera().zoom;
        const near = corners(env.state, zoom).find((k) => dist(k.at, p) <= 6 / zoom);
        const next = near ? { item: near.item, corner: near.corner } : null;
        if (next?.item !== hover?.item || next?.corner !== hover?.corner) {
          hover = next;
          cx.redraw();
        }
        return;
      }
      if (drag.kind === "draw") {
        drag.end = env.snap.point(p, cx, event);
        drag.shift = event.shiftKey;
        drag.alt = event.altKey;
        cx.redraw();
        return;
      }
      const c = drag;
      const item = c.shape.items[c.item];
      if (item?.geometry.type !== "rect") return;
      const r = radiusFromHandle(item.geometry, c.corner, p);
      // every corner moves together unless alt picks just this one
      const radii: [number, number, number, number] = event.altKey
        ? ([0, 1, 2, 3].map((i) => (i === c.corner ? r : (c.radii[i] ?? 0))) as [
            number,
            number,
            number,
            number,
          ])
        : [r, r, r, r];
      c.radii = radii;
      const shape: ShapeLayer = {
        ...c.shape,
        items: c.shape.items.map((it, i) =>
          i === c.item && it.geometry.type === "rect"
            ? { ...it, geometry: { ...it.geometry, radii } }
            : it,
        ),
      };
      sendShape({ doc: env.doc, params: { id: c.layer, shape }, fail: env.fail });
      cx.redraw();
    },
    up: () => {
      const d = drag;
      drag = null;
      if (d?.kind === "draw" && d.doc === env.doc) finish(d);
    },
    cancel: () => {
      drag = null;
    },
    key: (event) => {
      if (event.key === "Escape" && drag) {
        drag = null;
        return true;
      }
      return false;
    },
    draw: (g, cx) => {
      const zoom = cx.camera().zoom;
      const layer = activeShape(env.state);
      if (layer) outline(g, cx, shapePath(layer.shape).path, { faint: true });
      const cur = currentPath(env.doc, env.state);
      if (cur && o.mode === "path") outline(g, cx, cur.path);
      if (drag?.kind === "draw" && drag.doc === env.doc) {
        const geo = geometryOf(drag, o);
        if (geo) outline(g, cx, geometryPath(geo));
      }
      if (o.mode === "shape" && layer) {
        const live = drag?.kind === "corner" ? drag : null;
        layer.shape.items.forEach((it, item) => {
          if (it.geometry.type !== "rect") return;
          const rect =
            live && live.item === item ? { ...it.geometry, radii: live.radii } : it.geometry;
          if (live && live.item === item) outline(g, cx, geometryPath(rect));
          cornerHandles(rect, 8 / zoom).forEach((at, corner) => {
            const hot =
              (hover?.item === item && hover.corner === corner) ||
              (live?.item === item && live.corner === corner);
            knob(g, cx, at, hot);
          });
        });
      }
      return false;
    },
  };
}
