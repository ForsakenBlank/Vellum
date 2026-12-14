import { Eye, EyeOff, GripVertical, SlidersHorizontal, Trash2 } from "lucide-react";
import { Popover } from "radix-ui";
import { useEffect, useRef, useState } from "react";

import type { LayerState } from "../../../bindings/LayerState";
import type { NodeCatalogue } from "../../../bindings/NodeCatalogue";
import { IconButton } from "../../../components/Button";
import { Tooltip } from "../../../components/Tooltip";
import type { Thumb } from "../geometry";
import { BLEND_MODES } from "../labels";
import {
  dropPosition,
  fadePercent,
  filterRows,
  filterSummary,
  filterTitle,
  filtersShowing,
} from "../filters/filterList";

interface Props {
  layer: LayerState;
  /** the indent of the smart object's own row, in pixels */
  indent: number;
  catalogue: NodeCatalogue | null;
  maskThumb: Thumb | undefined;
  maskActive: boolean;
  command: (kind: string, params?: unknown) => void;
  onEdit: (filterId: number) => void;
  onMask: () => void;
  seal: () => void;
  renderThumb: (thumb: Thumb | undefined, label: string, active: boolean) => React.ReactNode;
}

/** a smart object's filters under its row: a header with one eye for all of them and the
 * filter mask, then each filter with its own eye, blend and fade. drag to reorder, double
 * click to edit. the last filter applied is on top, as in photoshop. */
export function SmartFilterRows({
  layer,
  indent,
  catalogue,
  maskThumb,
  maskActive,
  command,
  onEdit,
  onMask,
  seal,
  renderThumb,
}: Props) {
  const smart = layer.smart;
  const rows = filterRows(layer);
  const [drag, setDrag] = useState<{ from: number; over: number | null; above: boolean } | null>(
    null,
  );
  const latest = useRef(drag);
  useEffect(() => {
    latest.current = drag;
  });
  if (!smart || rows.length === 0) return null;

  const set = (filter: number, patch: Record<string, unknown>) => {
    command("image.smart.filter.set", { id: layer.id, filter, ...patch });
  };

  const startDrag = (e: React.PointerEvent, from: number) => {
    if (e.button !== 0 || (e.target as HTMLElement).closest("button,input,select")) return;
    const startY = e.clientY;
    let dragging = false;
    const hit = (clientY: number) => {
      const items = document.querySelectorAll<HTMLElement>(`[data-sf-layer="${String(layer.id)}"]`);
      for (const el of items) {
        const r = el.getBoundingClientRect();
        if (clientY >= r.top && clientY < r.bottom) {
          return {
            over: Number(el.dataset.sfIndex),
            above: (clientY - r.top) / r.height < 0.5,
          };
        }
      }
      return null;
    };
    const onMove = (m: PointerEvent) => {
      if (!dragging && Math.abs(m.clientY - startY) <= 4) return;
      dragging = true;
      const at = hit(m.clientY);
      setDrag({ from, over: at?.over ?? null, above: at?.above ?? true });
    };
    const finish = (apply: boolean) => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      const end = latest.current;
      setDrag(null);
      if (!apply || !dragging || !end || end.over === null) return;
      const to = dropPosition(end.from, end.over, end.above);
      const moved = smart.filters[end.from];
      if (to !== null && moved) set(moved.id, { index: to });
    };
    const onUp = () => {
      finish(true);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  const pad = `${String(indent + 22)}px`;
  const showing = filtersShowing(layer);
  return (
    <>
      <div
        data-testid="smart-filters-header"
        style={{ paddingLeft: pad }}
        className="flex h-8 items-center gap-1.5 pr-2 text-xs text-fg-muted"
      >
        <IconButton
          size="sm"
          label={smart.filtersVisible ? "Hide all smart filters" : "Show all smart filters"}
          icon={
            smart.filtersVisible ? <Eye className="size-3.5" /> : <EyeOff className="size-3.5" />
          }
          onClick={() => {
            command("image.smart.filter.set", { id: layer.id, allVisible: !smart.filtersVisible });
          }}
        />
        <Tooltip text="Paint on this to hide the filters in some places. Black hides them, white shows them.">
          <button
            type="button"
            aria-label={`${layer.name} smart filter mask`}
            data-testid="smart-filter-mask"
            onClick={onMask}
            className={smart.filterMask ? "" : "hidden"}
          >
            {renderThumb(maskThumb, `${layer.name} smart filter mask preview`, maskActive)}
          </button>
        </Tooltip>
        <span className={`min-w-0 flex-1 truncate ${showing ? "" : "opacity-60"}`}>
          Smart Filters
        </span>
      </div>
      {rows.map(({ filter, index }) => {
        const over = drag?.over === index && drag.from !== index;
        return (
          <div
            key={filter.id}
            data-sf-layer={layer.id}
            data-sf-index={index}
            data-testid={`smart-filter-${String(filter.id)}`}
            style={{ paddingLeft: pad }}
            title={filterSummary(catalogue, filter)}
            onPointerDown={(e) => {
              startDrag(e, index);
            }}
            onDoubleClick={(e) => {
              if ((e.target as HTMLElement).closest("button,input,select")) return;
              onEdit(filter.id);
            }}
            className={`relative flex h-8 items-center gap-1 pr-2 text-xs hover:bg-elevated ${filter.visible && smart.filtersVisible ? "" : "opacity-60"} ${drag?.from === index ? "bg-accent-soft" : ""}`}
          >
            {over && (
              <span
                className={`absolute inset-x-1 h-0.5 rounded-full bg-accent ${drag.above ? "top-0" : "bottom-0"}`}
              />
            )}
            <GripVertical aria-hidden className="size-3 shrink-0 cursor-grab text-fg-subtle" />
            <IconButton
              size="sm"
              label={filter.visible ? "Hide this smart filter" : "Show this smart filter"}
              icon={filter.visible ? <Eye className="size-3.5" /> : <EyeOff className="size-3.5" />}
              onClick={() => {
                set(filter.id, { visible: !filter.visible });
              }}
            />
            <span className="min-w-0 flex-1 truncate">{filterTitle(catalogue, filter.entry)}</span>
            {(filter.opacity < 1 || filter.blend !== "normal") && (
              <span className="shrink-0 text-2xs text-fg-subtle">
                {`${String(fadePercent(filter.opacity))}%`}
              </span>
            )}
            <Popover.Root>
              <Tooltip text="Blend mode and fade">
                <Popover.Trigger asChild>
                  <button
                    type="button"
                    aria-label={`Blending options for ${filterTitle(catalogue, filter.entry)}`}
                    className="flex size-6 items-center justify-center rounded-md text-fg-muted hover:bg-pressed hover:text-fg"
                  >
                    <SlidersHorizontal className="size-3.5" />
                  </button>
                </Popover.Trigger>
              </Tooltip>
              <Popover.Portal>
                <Popover.Content
                  align="end"
                  sideOffset={6}
                  aria-label="Smart filter blending"
                  className="z-[var(--z-popover)] flex w-60 animate-pop-in flex-col gap-2 rounded-lg bg-elevated p-3 text-xs shadow-pop"
                >
                  <p className="font-medium">{filterTitle(catalogue, filter.entry)}</p>
                  <label className="flex items-center justify-between gap-2">
                    Blend
                    <select
                      aria-label="Smart filter blend mode"
                      value={filter.blend}
                      onChange={(e) => {
                        set(filter.id, { blend: e.target.value });
                      }}
                      className="h-6 w-32 rounded-md border border-line bg-raised px-1.5 text-xs"
                    >
                      {BLEND_MODES.map(([id, label]) => (
                        <option key={id} value={id}>
                          {label}
                        </option>
                      ))}
                    </select>
                  </label>
                  <label className="flex items-center gap-2">
                    Fade
                    <input
                      type="range"
                      min={0}
                      max={100}
                      value={fadePercent(filter.opacity)}
                      aria-label="Smart filter fade"
                      onChange={(e) => {
                        set(filter.id, { opacity: Number(e.target.value) / 100 });
                      }}
                      onPointerUp={seal}
                      onKeyUp={seal}
                      className="h-4 flex-1 accent-(--accent)"
                    />
                    <span className="w-9 text-right tabular-nums">
                      {`${String(fadePercent(filter.opacity))}%`}
                    </span>
                  </label>
                  <button
                    type="button"
                    onClick={() => {
                      onEdit(filter.id);
                    }}
                    className="h-6 rounded-md border border-line bg-raised text-xs hover:bg-pressed"
                  >
                    Edit settings
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      set(filter.id, { remove: true });
                    }}
                    className="flex h-6 items-center justify-center gap-1.5 rounded-md border border-line bg-raised text-xs text-danger hover:border-danger"
                  >
                    <Trash2 className="size-3.5" />
                    Delete filter
                  </button>
                </Popover.Content>
              </Popover.Portal>
            </Popover.Root>
          </div>
        );
      })}
    </>
  );
}
