import {
  Brush,
  Circle,
  FilePlus,
  PaintBucket,
  Save,
  SquareDashed,
  SquareDashedMousePointer,
  Trash2,
  VectorSquare,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";

import type { ImageState } from "../../../bindings/ImageState";
import type { VectorPath } from "../../../bindings/VectorPath";
import { IconButton } from "../../../components/Button";
import { Tooltip } from "../../../components/Tooltip";
import { combineFor, findLayer } from "../geometry";
import { useImageTools } from "../store";
import { pathBounds } from "./bezier";
import { traceSub } from "./overlay";
import {
  deletePath,
  fillPath,
  makeSelection,
  makeShape,
  makeVectorMask,
  newPath,
  renamePath,
  saveWorkPath,
  strokePath,
  workPathFromSelection,
} from "./pathActions";
import { type PathTarget, sameTarget, useVector } from "./pathTarget";
import { shapePath } from "./shapeGeometry";

// photoshop's paths panel: the work path, saved paths, and the active layer's shape and
// vector mask paths. clicking one makes it the path the pen and selection tools work on.
// the buttons fill and stroke it on the current layer, select what it encloses, make a
// shape or vector mask from it, and make a work path from the selection.

/** a small picture of a path in the document's frame, white inside on grey */
export function PathThumb({
  path,
  width,
  height,
  label,
  size = 28,
}: {
  path: VectorPath;
  width: number;
  height: number;
  label: string;
  size?: number;
}) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const canvas = ref.current;
    const g = canvas?.getContext("2d");
    if (!canvas || !g) return;
    const dpr = window.devicePixelRatio || 1;
    canvas.width = size * dpr;
    canvas.height = size * dpr;
    const scale = (size * dpr) / Math.max(width, height, 1);
    const ox = (size * dpr - width * scale) / 2;
    const oy = (size * dpr - height * scale) / 2;
    g.fillStyle = "#555";
    g.fillRect(0, 0, canvas.width, canvas.height);
    g.fillStyle = "#777";
    g.fillRect(ox, oy, width * scale, height * scale);
    const cx = {
      toView: (x: number, y: number): [number, number] => [ox + x * scale, oy + y * scale],
    } as Parameters<typeof traceSub>[1];
    g.beginPath();
    for (const sub of path.subpaths) traceSub(g, cx, sub);
    g.fillStyle = "#fff";
    g.fill("nonzero");
    g.lineWidth = dpr;
    g.strokeStyle = "#fff";
    g.stroke();
  }, [path, width, height, size]);
  return (
    <canvas
      ref={ref}
      role="img"
      aria-label={label}
      style={{ width: size, height: size }}
      className="shrink-0 rounded-sm border border-line"
    />
  );
}

interface Row {
  target: PathTarget;
  name: string;
  path: VectorPath;
  italic: boolean;
  id: number | null;
}

function rowsOf(state: ImageState): Row[] {
  const rows: Row[] = state.paths.map((p) => ({
    target: { kind: "saved", id: p.id, work: p.work },
    name: p.name,
    path: p.path,
    italic: p.work,
    id: p.id,
  }));
  const active = state.active === null ? undefined : findLayer(state.layers, state.active);
  if (active?.shape) {
    rows.push({
      target: { kind: "shape", layer: active.id },
      name: `${active.name} shape path`,
      path: shapePath(active.shape).path,
      italic: true,
      id: null,
    });
  }
  if (active?.vectorMask) {
    rows.push({
      target: { kind: "mask", layer: active.id },
      name: `${active.name} vector mask`,
      path: active.vectorMask.path,
      italic: true,
      id: null,
    });
  }
  return rows;
}

export function PathsPanel({
  doc,
  state,
  fail,
}: {
  doc: string;
  state: ImageState;
  fail: (err: unknown) => void;
}) {
  const session = useVector();
  const [renaming, setRenaming] = useState<number | null>(null);
  const rows = rowsOf(state);
  const picked = session.doc === doc ? session.target : null;
  const anyPath = rows.some((r) => pathBounds(r.path) !== null);
  const work = state.paths.find((p) => p.work);
  return (
    <section id="paths-panel" aria-label="Paths" className="flex flex-col border-t border-line">
      <div className="flex items-center gap-0.5 px-2.5 pt-2 pb-1">
        <h3 className="flex-1 text-xs font-medium text-fg-muted">Paths</h3>
        <IconButton
          size="sm"
          label="Fill path with the foreground colour"
          disabled={!anyPath}
          icon={<PaintBucket className="size-3.5" />}
          onClick={() => {
            fillPath(doc, state, fail);
          }}
        />
        <IconButton
          size="sm"
          label="Stroke path with the brush"
          disabled={!anyPath}
          icon={<Brush className="size-3.5" />}
          onClick={() => {
            strokePath(doc, state, fail);
          }}
        />
        <IconButton
          size="sm"
          label="Make selection from path. Shift adds, Alt takes away"
          command="image.path.make_selection"
          disabled={!anyPath}
          icon={<SquareDashed className="size-3.5" />}
          onClick={(e) => {
            makeSelection(doc, state, combineFor("replace", e.shiftKey, e.altKey), fail);
          }}
        />
        <IconButton
          size="sm"
          label="Make work path from selection"
          disabled={!state.selection}
          icon={<SquareDashedMousePointer className="size-3.5" />}
          onClick={() => {
            workPathFromSelection(doc, state, fail);
          }}
        />
        <IconButton
          size="sm"
          label="Make shape layer from path"
          disabled={!anyPath}
          icon={<VectorSquare className="size-3.5" />}
          onClick={() => {
            makeShape(doc, state, fail);
          }}
        />
        <IconButton
          size="sm"
          label="Add vector mask from path"
          command="image.layer.add_vector_mask"
          disabled={state.active === null}
          icon={<Circle className="size-3.5" />}
          onClick={() => {
            makeVectorMask(doc, state, fail);
          }}
        />
        <IconButton
          size="sm"
          label="Save the work path"
          disabled={!work}
          icon={<Save className="size-3.5" />}
          onClick={() => {
            saveWorkPath(doc, state, fail);
          }}
        />
        <IconButton
          size="sm"
          label="New path"
          icon={<FilePlus className="size-3.5" />}
          onClick={() => {
            newPath(doc, state, fail);
          }}
        />
      </div>
      {rows.length === 0 ? (
        <p className="px-2.5 pb-2.5 text-2xs text-fg-subtle">
          Draw with the pen (P) or a shape tool in path mode to make a work path.
        </p>
      ) : (
        <ul aria-label="Path list" className="max-h-40 overflow-y-auto pb-1">
          {rows.map((r) => {
            const selected = sameTarget(picked, r.target);
            return (
              <li
                key={`${r.target.kind}-${String(r.id ?? (r.target.kind === "saved" ? r.target.id : r.target.layer))}`}
                aria-selected={selected}
                className={`flex items-center gap-1.5 px-2.5 py-0.5 ${selected ? "bg-accent-soft" : "hover:bg-elevated"}`}
              >
                <PathThumb
                  path={r.path}
                  width={state.width}
                  height={state.height}
                  label={`${r.name} preview`}
                />
                {renaming !== null && renaming === r.id ? (
                  <input
                    autoFocus
                    defaultValue={r.name}
                    aria-label="Path name"
                    onBlur={(e) => {
                      setRenaming(null);
                      const name = e.target.value.trim();
                      if (name && name !== r.name && r.id !== null)
                        renamePath(doc, state, r.id, name, fail);
                    }}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") e.currentTarget.blur();
                      if (e.key === "Escape") setRenaming(null);
                    }}
                    className="h-6 min-w-0 flex-1 rounded-sm bg-raised px-1 text-xs outline-none focus:shadow-(--ring)"
                  />
                ) : (
                  <Tooltip
                    text={
                      r.id !== null
                        ? "Click to work on it. Double click to rename"
                        : "Click to work on it"
                    }
                  >
                    <button
                      type="button"
                      className={`h-7 min-w-0 flex-1 truncate text-left text-xs ${r.italic ? "italic" : ""}`}
                      onClick={() => {
                        useVector.getState().pick(doc, selected ? null : r.target);
                        const tools = useImageTools.getState();
                        if (
                          !selected &&
                          tools.tool !== "pen" &&
                          tools.tool !== "pathSelect" &&
                          tools.tool !== "shape"
                        ) {
                          tools.set({ tool: "pathSelect" });
                        }
                      }}
                      onDoubleClick={() => {
                        if (r.id !== null) setRenaming(r.id);
                      }}
                    >
                      {r.name}
                    </button>
                  </Tooltip>
                )}
                {r.id !== null && (
                  <IconButton
                    size="sm"
                    label={`Delete ${r.name}`}
                    icon={<Trash2 className="size-3.5" />}
                    onClick={() => {
                      if (r.id !== null) deletePath(doc, r.id, fail);
                    }}
                  />
                )}
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
