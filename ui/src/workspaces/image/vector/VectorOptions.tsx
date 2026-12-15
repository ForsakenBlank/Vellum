import type { ImageState } from "../../../bindings/ImageState";
import type { PathOp } from "../../../bindings/PathOp";
import type { ShapeLayer } from "../../../bindings/ShapeLayer";
import type { StrokeAlign } from "../../../bindings/StrokeAlign";
import { Tooltip } from "../../../components/Tooltip";
import { ipc } from "../../../lib/ipc";
import { fromHex, toHex } from "../geometry";
import { Check, Num, Pick } from "../optionControls";
import { type DashStyle, type Rgba, type ShapeOptions, useImageTools } from "../store";
import { makeSelection, makeShape, makeVectorMask, setPathOp } from "./pathActions";
import { CUSTOM_SHAPES, type ShapeKind } from "./shapeGeometry";
import { DASHES, activeShape, dashStyle } from "./shapeTool";

// the options bar for the shape tools, the pens and the selection tools. fill and stroke
// settings are what new shapes get, and they change the active shape layer too, like
// photoshop's

const KINDS: [ShapeKind, string][] = [
  ["rect", "Rectangle"],
  ["ellipse", "Ellipse"],
  ["polygon", "Polygon"],
  ["line", "Line"],
  ["custom", "Custom"],
];

const OPS: ["new" | PathOp, string][] = [
  ["new", "New layer"],
  ["combine", "Combine"],
  ["subtract", "Subtract"],
  ["intersect", "Intersect"],
  ["exclude", "Exclude"],
];

const PATH_OPS: [PathOp, string, string][] = [
  ["combine", "Combine", "Add the picked subpaths to the ones before them"],
  ["subtract", "Subtract", "Cut the picked subpaths out of the ones before them"],
  ["intersect", "Intersect", "Keep only where the picked subpaths overlap the ones before them"],
  ["exclude", "Exclude", "Keep where they do not overlap"],
];

function ColorWell({
  label,
  tip,
  value,
  onChange,
}: {
  label: string;
  tip: string;
  value: Rgba | null;
  onChange: (v: Rgba | null) => void;
}) {
  return (
    <Tooltip text={tip}>
      <span className="flex items-center gap-1 text-2xs text-fg-subtle">
        <label className="flex items-center gap-1">
          <input
            type="checkbox"
            checked={value !== null}
            aria-label={`${label} on`}
            onChange={(e) => {
              onChange(e.target.checked ? [0, 0, 0, 1] : null);
            }}
            className="accent-(--accent)"
          />
          {label}
        </label>
        <input
          type="color"
          aria-label={`${label} colour`}
          disabled={value === null}
          value={toHex(value ?? [0, 0, 0])}
          onChange={(e) => {
            const rgb = fromHex(e.target.value);
            if (rgb) onChange([rgb[0], rgb[1], rgb[2], value?.[3] ?? 1]);
          }}
          className="h-5 w-7 cursor-pointer rounded-sm border border-line bg-transparent disabled:opacity-30"
        />
      </span>
    </Tooltip>
  );
}

/** the fill and stroke controls, shared by the shape tools and the selection tools */
function Appearance({
  doc,
  state,
  fail,
}: {
  doc: string;
  state: ImageState;
  fail: (e: unknown) => void;
}) {
  const t = useImageTools();
  const o = t.shape;
  const layer = activeShape(state);
  const patchLayer = (patch: Partial<ShapeLayer>) => {
    if (!layer) return;
    ipc
      .imageCommand(doc, "image.shape.set", { id: layer.id, shape: { ...layer.shape, ...patch } })
      .catch(fail);
  };
  // the active shape layer shows its own settings, so the bar reads what it will change
  const fill = layer ? layer.shape.fill : o.fill;
  const stroke = layer ? layer.shape.stroke : null;
  const strokeColor = layer ? (stroke?.color ?? null) : o.stroke;
  const width = stroke?.width ?? o.strokeWidth;
  const dash: DashStyle = stroke ? dashStyle(stroke.dash) : o.dash;
  const align: StrokeAlign = stroke?.align ?? o.align;
  const set = (patch: Partial<ShapeOptions>) => {
    t.set({ shape: { ...o, ...patch } });
  };
  const strokeLayer = (
    patch: Partial<{ color: Rgba | null; width: number; dash: DashStyle; align: StrokeAlign }>,
  ) => {
    if (!layer) return;
    const color = patch.color === undefined ? strokeColor : patch.color;
    patchLayer({
      stroke: color
        ? {
            color,
            width: patch.width ?? width,
            align: patch.align ?? align,
            dash: DASHES[patch.dash ?? dash],
          }
        : null,
    });
  };
  return (
    <>
      <ColorWell
        label="Fill"
        tip="The colour inside the shape. Untick for no fill"
        value={fill}
        onChange={(v) => {
          set({ fill: v });
          patchLayer({ fill: v });
        }}
      />
      <ColorWell
        label="Stroke"
        tip="The line along the shape's edge. Untick for no stroke"
        value={strokeColor}
        onChange={(v) => {
          set({ stroke: v });
          strokeLayer({ color: v });
        }}
      />
      <Num
        label="Width"
        tip="How thick the stroke is, in pixels"
        value={width}
        min={0.5}
        max={200}
        step={0.5}
        unit="px"
        onChange={(v) => {
          set({ strokeWidth: v });
          strokeLayer({ width: v });
        }}
      />
      <Pick
        label="Stroke dashes"
        value={dash}
        options={[
          ["solid", "Solid"],
          ["dashed", "Dashed"],
          ["dotted", "Dotted"],
        ]}
        onChange={(v) => {
          set({ dash: v });
          strokeLayer({ dash: v });
        }}
      />
      <Pick
        label="Stroke alignment"
        value={align}
        options={[
          ["inside", "Inside"],
          ["center", "Centre"],
          ["outside", "Outside"],
        ]}
        onChange={(v) => {
          set({ align: v });
          strokeLayer({ align: v });
        }}
      />
    </>
  );
}

export function ShapeOptionsBar({
  doc,
  state,
  fail,
}: {
  doc: string;
  state: ImageState;
  fail: (e: unknown) => void;
}) {
  const t = useImageTools();
  const o = t.shape;
  const set = (patch: Partial<ShapeOptions>) => {
    t.set({ shape: { ...o, ...patch } });
  };
  const layer = activeShape(state);
  const rects = layer?.shape.items.filter((i) => i.geometry.type === "rect") ?? [];
  const firstRect = rects[0]?.geometry;
  return (
    <>
      <Pick
        label="Shape"
        value={o.kind}
        options={KINDS}
        onChange={(v) => {
          set({ kind: v });
        }}
      />
      <Pick
        label="Draw"
        value={o.mode}
        options={[
          ["shape", "Shape layer"],
          ["path", "Path"],
        ]}
        onChange={(v) => {
          set({ mode: v });
        }}
      />
      <label className="flex items-center gap-1.5 text-2xs text-fg-subtle">
        Operation
        <select
          aria-label="Path operation"
          value={o.op}
          onChange={(e) => {
            set({ op: e.target.value as ShapeOptions["op"] });
          }}
          className="h-6 rounded-md border border-line bg-raised px-1 text-xs text-fg"
        >
          {OPS.map(([id, name]) => (
            <option key={id} value={id}>
              {name}
            </option>
          ))}
        </select>
      </label>
      {o.mode === "shape" && <Appearance doc={doc} state={state} fail={fail} />}
      {o.kind === "rect" && (
        <Num
          label="Corners"
          tip="Corner radius. Drag the knobs inside a rectangle's corners to round them, Alt for one corner"
          value={firstRect?.type === "rect" ? firstRect.radii[0] : o.radius}
          min={0}
          max={500}
          unit="px"
          onChange={(v) => {
            set({ radius: v });
            if (layer && rects.length > 0) {
              const shape: ShapeLayer = {
                ...layer.shape,
                items: layer.shape.items.map((i) =>
                  i.geometry.type === "rect"
                    ? { ...i, geometry: { ...i.geometry, radii: [v, v, v, v] } }
                    : i,
                ),
              };
              ipc.imageCommand(doc, "image.shape.set", { id: layer.id, shape }).catch(fail);
            }
          }}
        />
      )}
      {o.kind === "polygon" && (
        <>
          <Num
            label="Sides"
            tip="How many sides or points"
            value={o.sides}
            min={3}
            max={100}
            onChange={(v) => {
              set({ sides: v });
            }}
          />
          <Check
            label="Star"
            tip="Points instead of flat sides"
            checked={o.star}
            onChange={(v) => {
              set({ star: v });
            }}
          />
          {o.star && (
            <Num
              label="Indent"
              tip="How far in the star's inner corners go"
              value={Math.round((1 - o.inset) * 100)}
              min={5}
              max={95}
              unit="%"
              onChange={(v) => {
                set({ inset: 1 - v / 100 });
              }}
            />
          )}
        </>
      )}
      {o.kind === "line" && (
        <>
          <Num
            label="Weight"
            tip="How thick the line is"
            value={o.weight}
            min={1}
            max={200}
            unit="px"
            onChange={(v) => {
              set({ weight: v });
            }}
          />
          <Check
            label="Arrow at start"
            tip="An arrowhead where the drag began"
            checked={o.arrowStart}
            onChange={(v) => {
              set({ arrowStart: v });
            }}
          />
          <Check
            label="Arrow at end"
            tip="An arrowhead where the drag ended"
            checked={o.arrowEnd}
            onChange={(v) => {
              set({ arrowEnd: v });
            }}
          />
        </>
      )}
      {o.kind === "custom" && (
        <div role="radiogroup" aria-label="Custom shape" className="flex gap-0.5">
          {CUSTOM_SHAPES.map((name) => (
            <Tooltip key={name} text={name}>
              <button
                type="button"
                role="radio"
                aria-checked={o.custom === name}
                aria-label={name}
                onClick={() => {
                  set({ custom: name });
                }}
                className={`h-6 rounded-md border px-1.5 text-2xs ${o.custom === name ? "border-accent bg-accent-soft text-accent-text" : "border-line text-fg-muted hover:text-fg"}`}
              >
                {name}
              </button>
            </Tooltip>
          ))}
        </div>
      )}
      <span className="text-2xs text-fg-subtle">
        Shift squares it, Alt draws from the middle. Shift or Alt before dragging adds or cuts.
      </span>
    </>
  );
}

/** the pen's options: which pen, auto add and delete, and the make buttons */
export function PenOptionsBar({
  doc,
  state,
  fail,
}: {
  doc: string;
  state: ImageState;
  fail: (e: unknown) => void;
}) {
  const t = useImageTools();
  return (
    <>
      <Pick
        label="Pen"
        value={t.penKind}
        options={[
          ["pen", "Pen"],
          ["curvature", "Curvature pen"],
        ]}
        onChange={(v) => {
          t.set({ penKind: v });
        }}
      />
      {t.penKind === "pen" && (
        <Check
          label="Auto add and delete"
          tip="Click a segment to add an anchor, or an anchor to delete it"
          checked={t.autoAddDelete}
          onChange={(v) => {
            t.set({ autoAddDelete: v });
          }}
        />
      )}
      <MakeButtons doc={doc} state={state} fail={fail} />
      <span className="text-2xs text-fg-subtle">
        {t.penKind === "pen"
          ? "Click for corners, drag for curves, Alt while dragging breaks the handles. Click the first point to close, Enter ends."
          : "Click points and the curve runs through them. Alt click or double click a point for a corner. Enter ends."}
      </span>
    </>
  );
}

function MakeButtons({
  doc,
  state,
  fail,
}: {
  doc: string;
  state: ImageState;
  fail: (e: unknown) => void;
}) {
  const button = (label: string, tip: string, action: () => void) => (
    <Tooltip text={tip}>
      <button
        type="button"
        onClick={action}
        className="h-6 rounded-md border border-line bg-raised px-2 text-2xs text-fg-muted hover:text-fg"
      >
        {label}
      </button>
    </Tooltip>
  );
  return (
    <div role="group" aria-label="Make" className="flex items-center gap-1 text-2xs text-fg-subtle">
      Make
      {button("Selection", "Select what the path encloses", () => {
        makeSelection(doc, state, "replace", fail);
      })}
      {button("Mask", "Hide the current layer outside the path, as a vector mask", () => {
        makeVectorMask(doc, state, fail);
      })}
      {button(
        "Shape",
        "A new shape layer from the path, with the shape tool's fill and stroke",
        () => {
          makeShape(doc, state, fail);
        },
      )}
    </div>
  );
}

/** path and direct selection: which one, the path operations, and the make buttons */
export function SelectOptionsBar({
  doc,
  state,
  fail,
}: {
  doc: string;
  state: ImageState;
  fail: (e: unknown) => void;
}) {
  const t = useImageTools();
  return (
    <>
      <Pick
        label="Select"
        value={t.pathSelect}
        options={[
          ["path", "Path selection"],
          ["direct", "Direct selection"],
        ]}
        onChange={(v) => {
          t.set({ pathSelect: v });
        }}
      />
      <div role="group" aria-label="Path operations" className="flex gap-0.5">
        {PATH_OPS.map(([op, label, tip]) => (
          <Tooltip key={op} text={tip}>
            <button
              type="button"
              onClick={() => {
                setPathOp(doc, state, op, fail);
              }}
              className="h-6 rounded-md border border-line bg-raised px-2 text-2xs text-fg-muted hover:text-fg"
            >
              {label}
            </button>
          </Tooltip>
        ))}
      </div>
      {activeShape(state) && <Appearance doc={doc} state={state} fail={fail} />}
      <MakeButtons doc={doc} state={state} fail={fail} />
      <span className="text-2xs text-fg-subtle">
        {t.pathSelect === "path"
          ? "Click a path to pick it, Shift adds. Drag to move, arrows nudge, Delete removes."
          : "Drag anchors and handles. Alt on a handle breaks it, Alt click an anchor for corner or smooth."}
      </span>
    </>
  );
}
