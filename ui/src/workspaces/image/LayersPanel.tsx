import {
  Box,
  ChevronDown,
  ChevronRight,
  CornerLeftDown,
  Copy,
  Eye,
  EyeOff,
  FolderPlus,
  Link2,
  Lock,
  Merge,
  Move,
  Paintbrush,
  Plus,
  Search,
  Sparkles,
  WandSparkles,
  SquareDashed,
  Trash2,
  Type,
  Unlink,
} from "lucide-react";
import { ContextMenu } from "radix-ui";
import { Fragment, useEffect, useRef, useState } from "react";

import type { ImageState } from "../../bindings/ImageState";
import type { LayerState } from "../../bindings/LayerState";
import type { Locks } from "../../bindings/Locks";
import type { NodeCatalogue } from "../../bindings/NodeCatalogue";
import { IconButton } from "../../components/Button";
import { menuContent, menuItem, menuSeparator } from "../../components/menuStyles";
import { Tooltip } from "../../components/Tooltip";
import { ipc } from "../../lib/ipc";
import { runCommand } from "../../state/commands";
import { canCutOut } from "./cutout/cutoutModel";
import { type LayerRow, type Thumb, findLayer, layerRows, thumbKey } from "./geometry";
import { BLEND_MODES, LABELS } from "./labels";
import { SmartFilterRows } from "./smart/SmartFilterRows";
import { filterMaskKey, smartKind } from "./smart/smartObjects";
import { useImageTools } from "./store";
import { activeEffects, badgeText, canStyle, isEmpty, normalizeStyle } from "./style/styleModel";
import { useStyleClipboard } from "./style/styleStore";
import { useVector } from "./vector/pathTarget";
import { PathThumb } from "./vector/PathsPanel";

interface Props {
  doc: string;
  state: ImageState;
  thumbs: Map<string, Thumb>;
  fail: (err: unknown) => void;
  /** a layer whose mask is shown on its own, alt clicking its mask thumbnail */
  maskView: number | null;
  setMaskView: (id: number | null) => void;
  catalogue: NodeCatalogue | null;
  /** linked smart objects whose file is gone */
  missing: ReadonlySet<number>;
  smart: SmartActions;
  styles: StyleActions;
}

/** what the layers panel can ask for on a layer's style */
export interface StyleActions {
  open: (layer: number) => void;
  copy: (layer: LayerState) => void;
  paste: (layer: LayerState) => void;
  clear: (layer: LayerState) => void;
  /** hides or shows every effect of the style without losing its settings */
  toggleHidden: (layer: LayerState) => void;
}

/** what the layers panel can ask for on a smart object or the layer it could become */
export interface SmartActions {
  convert: (layer: number) => void;
  editContents: (layer: number) => void;
  update: (layer: number) => void;
  relink: (layer: number) => void;
  rasterize: (layer: number) => void;
  /** opens the filter gallery on a layer, or on one of its smart filters */
  filters: (layer: number, filter: number | null) => void;
}

function ThumbCanvas({
  thumb,
  label,
  active,
}: {
  thumb: Thumb | undefined;
  label: string;
  active: boolean;
}) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const c = ref.current;
    if (!c || !thumb) return;
    c.width = thumb.width;
    c.height = thumb.height;
    c.getContext("2d")?.putImageData(new ImageData(thumb.pixels, thumb.width, thumb.height), 0, 0);
  }, [thumb]);
  return (
    <span
      className={`checker flex size-8 shrink-0 items-center justify-center overflow-hidden rounded-sm border ${active ? "border-accent" : "border-line"}`}
    >
      <canvas ref={ref} aria-label={label} className="max-h-full max-w-full object-contain" />
    </span>
  );
}

export function LayersPanel({
  doc,
  state,
  thumbs,
  fail,
  maskView,
  setMaskView,
  catalogue,
  missing,
  smart,
  styles,
}: Props) {
  const [query, setQuery] = useState("");
  const [renaming, setRenaming] = useState<number | null>(null);
  const [drag, setDrag] = useState<{
    id: number;
    over: number | null;
    where: "above" | "below" | "into";
  } | null>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const rows = layerRows(state.layers, query);
  const active = state.active === null ? undefined : findLayer(state.layers, state.active);

  const command = (kind: string, params: unknown = {}) => {
    ipc.imageCommand(doc, kind, params).catch(fail);
  };
  const props = (id: number, patch: Record<string, unknown>) => {
    command("image.layer.props", { id, ...patch });
  };
  const seal = () => {
    ipc.sealDocument(doc).catch(() => undefined);
  };
  const select = (id: number, target: "pixels" | "mask") => {
    command("image.layer.select", { id, target });
  };

  const drop = () => {
    if (!drag || drag.over === null || drag.over === drag.id) {
      setDrag(null);
      return;
    }
    const target = rows.find((r) => r.layer.id === drag.over);
    setDrag(null);
    if (!target) return;
    if (drag.where === "into" && target.layer.group) {
      command("image.layer.move", {
        id: drag.id,
        parent: target.layer.id,
        index: target.layer.children.length,
      });
      return;
    }
    // rows run top first, so "above" a row means one higher in its list
    const index = drag.where === "above" ? target.index + 1 : target.index;
    command("image.layer.move", { id: drag.id, parent: target.parent, index });
  };

  const rowAt = (clientY: number): { row: LayerRow; where: "above" | "below" | "into" } | null => {
    const items = listRef.current?.querySelectorAll<HTMLElement>("[data-layer]");
    for (const el of items ?? []) {
      const r = el.getBoundingClientRect();
      if (clientY < r.top || clientY >= r.bottom) continue;
      const row = rows.find((x) => String(x.layer.id) === el.dataset.layer);
      if (!row) return null;
      const t = (clientY - r.top) / r.height;
      const where = row.layer.group && t > 0.3 && t < 0.7 ? "into" : t < 0.5 ? "above" : "below";
      return { row, where };
    }
    return null;
  };

  const locks = active?.locks;
  const setLock = (key: keyof Locks) => {
    if (!active || !locks) return;
    props(active.id, { locks: { ...locks, [key]: !locks[key] } });
  };

  return (
    <section aria-label="Layers" className="flex min-h-64 flex-1 flex-col">
      <div className="flex flex-col gap-1.5 border-b border-line px-2.5 py-2">
        <div className="flex items-center gap-1.5">
          <select
            aria-label="Blend mode"
            disabled={!active}
            value={
              active?.group && active.passThrough ? "passThrough" : (active?.blend ?? "normal")
            }
            onChange={(e) => {
              if (!active) return;
              if (e.target.value === "passThrough") props(active.id, { passThrough: true });
              else props(active.id, { blend: e.target.value });
            }}
            className="h-(--row-sm) min-w-0 flex-1 rounded-md border border-line bg-raised px-1.5 text-xs text-fg"
          >
            {active?.group && <option value="passThrough">Pass Through</option>}
            {BLEND_MODES.map(([id, label]) => (
              <option key={id} value={id}>
                {label}
              </option>
            ))}
          </select>
          <Percent
            label="Opacity"
            value={active?.opacity}
            onChange={(v) => {
              if (active) props(active.id, { opacity: v });
            }}
            onCommit={seal}
          />
        </div>
        <div className="flex items-center gap-1">
          <span className="text-2xs text-fg-subtle">Lock</span>
          <IconButton
            size="sm"
            label="Lock see through pixels"
            active={!!locks?.transparency}
            disabled={!active}
            icon={<SquareDashed className="size-3.5" />}
            onClick={() => {
              setLock("transparency");
            }}
          />
          <IconButton
            size="sm"
            label="Lock painting"
            active={!!locks?.pixels}
            disabled={!active}
            icon={<Paintbrush className="size-3.5" />}
            onClick={() => {
              setLock("pixels");
            }}
          />
          <IconButton
            size="sm"
            label="Lock position"
            active={!!locks?.position}
            disabled={!active}
            icon={<Move className="size-3.5" />}
            onClick={() => {
              setLock("position");
            }}
          />
          <IconButton
            size="sm"
            label="Lock everything"
            active={!!locks?.all}
            disabled={!active}
            icon={<Lock className="size-3.5" />}
            onClick={() => {
              setLock("all");
            }}
          />
          <span className="flex-1" />
          <Percent
            label="Fill"
            value={active?.fill}
            onChange={(v) => {
              if (active) props(active.id, { fill: v });
            }}
            onCommit={seal}
          />
        </div>
        <label className="flex h-(--row-sm) items-center gap-1.5 rounded-md border border-line bg-raised px-1.5 focus-within:border-accent-line">
          <Search className="size-3.5 text-fg-subtle" />
          <input
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
            }}
            placeholder="Find layers by name, colour or kind"
            aria-label="Find layers"
            className="min-w-0 flex-1 bg-transparent text-xs outline-none placeholder:text-fg-subtle"
          />
        </label>
      </div>

      <div
        ref={listRef}
        role="tree"
        aria-label="Layer list"
        className="min-h-0 flex-1 overflow-y-auto py-1"
        onPointerMove={(e) => {
          if (!drag) return;
          const hit = rowAt(e.clientY);
          setDrag({ ...drag, over: hit?.row.layer.id ?? null, where: hit?.where ?? "above" });
        }}
        onPointerUp={drop}
        onPointerLeave={() => {
          if (drag) setDrag(null);
        }}
      >
        {rows.length === 0 && (
          <p className="px-3 py-6 text-center text-xs text-fg-subtle">
            {query ? "No layer matches." : "No layers yet."}
          </p>
        )}
        {rows.map((row) => {
          const l = row.layer;
          const selected = l.id === state.active;
          const over = drag?.over === l.id && drag.id !== l.id;
          const label = LABELS.find(([id]) => id === l.label);
          return (
            <Fragment key={l.id}>
              <ContextMenu.Root>
                <ContextMenu.Trigger asChild>
                  <div
                    onContextMenu={() => {
                      select(l.id, "pixels");
                    }}
                    role="treeitem"
                    aria-selected={selected}
                    aria-expanded={l.group ? l.expanded : undefined}
                    data-layer={l.id}
                    tabIndex={selected ? 0 : -1}
                    onPointerDown={(e) => {
                      if (e.button !== 0 || (e.target as HTMLElement).closest("button,input"))
                        return;
                      const startY = e.clientY;
                      const onMove = (m: PointerEvent) => {
                        if (Math.abs(m.clientY - startY) > 4) {
                          setDrag({ id: l.id, over: null, where: "above" });
                          window.removeEventListener("pointermove", onMove);
                        }
                      };
                      window.addEventListener("pointermove", onMove);
                      window.addEventListener(
                        "pointerup",
                        () => {
                          window.removeEventListener("pointermove", onMove);
                        },
                        { once: true },
                      );
                    }}
                    onClick={(e) => {
                      if ((e.target as HTMLElement).closest("button,input")) return;
                      select(l.id, "pixels");
                    }}
                    onKeyDown={(e) => {
                      if (e.key === "F2") setRenaming(l.id);
                    }}
                    style={{ paddingLeft: `${String(6 + row.depth * 14)}px` }}
                    className={`relative flex h-11 items-center gap-1.5 pr-2 text-xs ${selected ? "bg-accent-soft" : "hover:bg-elevated"} ${l.visible ? "" : "opacity-60"} ${over && drag.where === "into" ? "ring-1 ring-accent ring-inset" : ""}`}
                  >
                    {over && drag.where !== "into" && (
                      <span
                        className={`absolute inset-x-1 h-0.5 rounded-full bg-accent ${drag.where === "above" ? "top-0" : "bottom-0"}`}
                      />
                    )}
                    {label && l.label !== "none" && (
                      <span
                        aria-hidden
                        className="absolute inset-y-1 left-0.5 w-1 rounded-full"
                        style={{ background: label[2] }}
                      />
                    )}
                    <IconButton
                      size="sm"
                      label={l.visible ? "Hide this layer" : "Show this layer"}
                      icon={
                        l.visible ? <Eye className="size-3.5" /> : <EyeOff className="size-3.5" />
                      }
                      onClick={() => {
                        props(l.id, { visible: !l.visible });
                      }}
                    />
                    {l.group ? (
                      <IconButton
                        size="sm"
                        label={l.expanded ? "Close the group" : "Open the group"}
                        icon={
                          l.expanded ? (
                            <ChevronDown className="size-3.5" />
                          ) : (
                            <ChevronRight className="size-3.5" />
                          )
                        }
                        onClick={() => {
                          props(l.id, { expanded: !l.expanded });
                        }}
                      />
                    ) : l.clipped ? (
                      <Tooltip text="Clipped to the layer below">
                        <CornerLeftDown
                          aria-label="Clipped to the layer below"
                          className="size-3.5 shrink-0 text-fg-subtle"
                        />
                      </Tooltip>
                    ) : null}
                    <button
                      type="button"
                      aria-label={`${l.name} pixels`}
                      className="relative"
                      title={l.smart ? "Double click to edit the contents" : undefined}
                      onClick={() => {
                        select(l.id, "pixels");
                      }}
                      onDoubleClick={() => {
                        if (l.smart) smart.editContents(l.id);
                      }}
                    >
                      <ThumbCanvas
                        thumb={thumbs.get(thumbKey(l.id, false))}
                        label={`${l.name} preview`}
                        active={selected && state.target === "pixels" && l.mask !== null}
                      />
                      {l.smart && <SmartBadge layer={l} missing={missing} />}
                    </button>
                    {l.mask && (
                      <Tooltip text="Click to paint the mask. Alt click to see it on its own, Shift click to turn it off.">
                        <button
                          type="button"
                          aria-label={`${l.name} mask`}
                          onClick={(e) => {
                            if (e.altKey) setMaskView(maskView === l.id ? null : l.id);
                            else if (e.shiftKey) props(l.id, { maskEnabled: !l.mask?.enabled });
                            else select(l.id, "mask");
                          }}
                          className={l.mask.enabled ? "" : "opacity-40"}
                        >
                          <ThumbCanvas
                            thumb={thumbs.get(thumbKey(l.id, true))}
                            label={`${l.name} mask preview`}
                            active={selected && state.target === "mask"}
                          />
                        </button>
                      </Tooltip>
                    )}
                    {l.vectorMask && (
                      <Tooltip text="Vector mask. Click to edit it with the pen and direct selection, Shift click to turn it off.">
                        <button
                          type="button"
                          aria-label={`${l.name} vector mask`}
                          onClick={(e) => {
                            const v = l.vectorMask;
                            if (!v) return;
                            if (e.shiftKey) {
                              command("image.vector_mask.set", {
                                id: l.id,
                                mask: { ...v, enabled: !v.enabled },
                              });
                              return;
                            }
                            select(l.id, "pixels");
                            useVector.getState().pick(doc, { kind: "mask", layer: l.id });
                            const tools = useImageTools.getState();
                            if (tools.tool !== "pen" && tools.tool !== "pathSelect") {
                              tools.set({ tool: "pathSelect", pathSelect: "direct" });
                            }
                          }}
                          className={l.vectorMask.enabled ? "" : "opacity-40"}
                        >
                          <PathThumb
                            path={l.vectorMask.path}
                            width={state.width}
                            height={state.height}
                            label={`${l.name} vector mask preview`}
                            size={32}
                          />
                        </button>
                      </Tooltip>
                    )}
                    {renaming === l.id ? (
                      <input
                        autoFocus
                        defaultValue={l.name}
                        aria-label="Layer name"
                        onBlur={(e) => {
                          setRenaming(null);
                          const name = e.target.value.trim();
                          if (name && name !== l.name) props(l.id, { name });
                        }}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") e.currentTarget.blur();
                          if (e.key === "Escape") setRenaming(null);
                        }}
                        className="min-w-0 flex-1 rounded-sm bg-raised px-1 outline-none focus:shadow-(--ring)"
                      />
                    ) : (
                      <span
                        className="min-w-0 flex-1 truncate"
                        title="Double click to rename"
                        onDoubleClick={() => {
                          setRenaming(l.id);
                        }}
                      >
                        {l.name}
                      </span>
                    )}
                    {l.style && !isEmpty(normalizeStyle(l.style)) && (
                      <Tooltip text={`${badgeText(l.style)}. Click to edit the layer style.`}>
                        <button
                          type="button"
                          data-testid="fx-badge"
                          aria-label={`Layer style on ${l.name}: ${activeEffects(l.style).join(", ") || "no effects on"}`}
                          onClick={() => {
                            styles.open(l.id);
                          }}
                          className={`shrink-0 rounded-sm border border-line px-1 text-2xs font-semibold italic ${l.style.hidden || activeEffects(l.style).length === 0 ? "text-fg-subtle line-through" : "text-accent-text"}`}
                        >
                          fx
                        </button>
                      </Tooltip>
                    )}
                    {l.smart && missing.has(l.id) && (
                      <Tooltip text={smartKind(l, missing)}>
                        <span className="shrink-0 text-2xs text-danger">Missing</span>
                      </Tooltip>
                    )}
                    {l.origin === "text" && (
                      <Tooltip text="Imported text, kept as pixels">
                        <Type
                          aria-label="Imported text"
                          className="size-3.5 shrink-0 text-fg-subtle"
                        />
                      </Tooltip>
                    )}
                    {(l.locks.all ||
                      l.locks.pixels ||
                      l.locks.position ||
                      l.locks.transparency) && (
                      <Lock aria-label="Locked" className="size-3 shrink-0 text-fg-subtle" />
                    )}
                    {l.blend !== "normal" && (
                      <span className="shrink-0 text-2xs text-fg-subtle">
                        {BLEND_MODES.find(([m]) => m === l.blend)?.[1]}
                      </span>
                    )}
                  </div>
                </ContextMenu.Trigger>
                <LayerMenu
                  layer={l}
                  missing={missing}
                  smart={smart}
                  styles={styles}
                  command={command}
                />
              </ContextMenu.Root>
              {l.smart && (
                <SmartFilterRows
                  layer={l}
                  indent={6 + row.depth * 14}
                  catalogue={catalogue}
                  maskThumb={thumbs.get(filterMaskKey(l.id))}
                  maskActive={selected && state.target === "filterMask"}
                  command={command}
                  onEdit={(filter) => {
                    smart.filters(l.id, filter);
                  }}
                  onMask={() => {
                    command("image.smart.filter_mask", { id: l.id });
                  }}
                  seal={seal}
                  renderThumb={(thumb, label, active) => (
                    <ThumbCanvas thumb={thumb} label={label} active={active} />
                  )}
                />
              )}
            </Fragment>
          );
        })}
      </div>

      <div className="flex items-center gap-0.5 border-t border-line px-1.5 py-1">
        <select
          aria-label="Colour label"
          disabled={!active}
          value={active?.label ?? "none"}
          onChange={(e) => {
            if (active) props(active.id, { label: e.target.value });
          }}
          className="h-6 w-20 rounded-md border border-line bg-raised px-1 text-2xs text-fg"
        >
          {LABELS.map(([id, name]) => (
            <option key={id} value={id}>
              {name}
            </option>
          ))}
        </select>
        <span className="flex-1" />
        <IconButton
          size="sm"
          label="Clipping mask"
          command="image.layer.clip"
          active={!!active?.clipped}
          disabled={!active}
          icon={<CornerLeftDown className="size-3.5" />}
          onClick={() => {
            if (active) props(active.id, { clipped: !active.clipped });
          }}
        />
        <IconButton
          size="sm"
          label="Add layer mask"
          command="image.layer.add_mask"
          disabled={!active || active.mask !== null}
          icon={<SquareDashed className="size-3.5" />}
          onClick={() => {
            command("image.mask.add", { reveal: true });
          }}
        />
        <IconButton
          size="sm"
          label="New group"
          icon={<FolderPlus className="size-3.5" />}
          onClick={() => {
            command("image.layer.add", { group: true });
          }}
        />
        <IconButton
          size="sm"
          label="New layer"
          command="image.layer.new"
          icon={<Plus className="size-3.5" />}
          onClick={() => {
            command("image.layer.add");
          }}
        />
        <IconButton
          size="sm"
          label={active?.mask?.cutout ? "Touch up the cutout" : "Remove background"}
          command="image.remove_background"
          active={!!active?.mask?.cutout}
          disabled={!canCutOut(active)}
          icon={<WandSparkles className="size-3.5" />}
          onClick={() => {
            void runCommand("image.remove_background");
          }}
        />
        <IconButton
          size="sm"
          label="Filter gallery"
          command="image.filter_gallery"
          disabled={!active || active.group || !!active.adjustment || !!active.fillLayer}
          icon={<Sparkles className="size-3.5" />}
          onClick={() => {
            if (active) smart.filters(active.id, null);
          }}
        />
        <IconButton
          size="sm"
          label="Duplicate layer"
          disabled={!active}
          icon={<Copy className="size-3.5" />}
          onClick={() => {
            command("image.layer.duplicate");
          }}
        />
        <IconButton
          size="sm"
          label="Merge down"
          command="image.layer.merge_down"
          disabled={!active}
          icon={<Merge className="size-3.5" />}
          onClick={() => {
            command("image.layer.merge_down");
          }}
        />
        <IconButton
          size="sm"
          label={state.target === "mask" ? "Delete the layer mask" : "Delete layer"}
          disabled={!active}
          icon={<Trash2 className="size-3.5" />}
          onClick={() => {
            if (state.target === "mask") command("image.mask.remove");
            else command("image.layer.remove");
          }}
        />
      </div>
    </section>
  );
}

/** the corner mark that says a layer is a smart object, and whether it follows a file */
function SmartBadge({ layer, missing }: { layer: LayerState; missing: ReadonlySet<number> }) {
  const gone = missing.has(layer.id);
  const Icon = gone ? Unlink : layer.smart?.linked != null ? Link2 : Box;
  return (
    <span
      data-testid="smart-badge"
      role="img"
      aria-label={smartKind(layer, missing)}
      className={`absolute -right-1 -bottom-1 flex size-3.5 items-center justify-center rounded-full border border-line bg-raised ${gone ? "text-danger" : "text-accent-text"}`}
    >
      <Icon className="size-2.5" />
    </span>
  );
}

/** the right click menu of a layer: smart object actions, and the filter gallery */
function LayerMenu({
  layer,
  missing,
  smart,
  styles,
  command,
}: {
  layer: LayerState;
  missing: ReadonlySet<number>;
  smart: SmartActions;
  styles: StyleActions;
  command: (kind: string, params?: unknown) => void;
}) {
  const copied = useStyleClipboard((c) => c.copied);
  const styleable = canStyle(layer);
  const hasStyle = layer.style !== null && !isEmpty(normalizeStyle(layer.style));
  const vector = layer.vectorMask;
  const object = layer.smart;
  const plain = !layer.group && !layer.adjustment && !layer.fillLayer;
  const item = (label: string, run: () => void, disabled = false) => (
    <ContextMenu.Item className={menuItem} disabled={disabled} onSelect={run}>
      {label}
    </ContextMenu.Item>
  );
  return (
    <ContextMenu.Portal>
      <ContextMenu.Content className={menuContent} aria-label={`${layer.name} actions`}>
        {object ? (
          <>
            {item("Edit contents", () => {
              smart.editContents(layer.id);
            })}
            {object.linked !== null && (
              <>
                {item("Update from file", () => {
                  smart.update(layer.id);
                })}
                {item(
                  missing.has(layer.id) ? "Relink to file…" : "Replace with another file…",
                  () => {
                    smart.relink(layer.id);
                  },
                )}
              </>
            )}
            <ContextMenu.Separator className={menuSeparator} />
            {item("Add smart filter…", () => {
              smart.filters(layer.id, null);
            })}
            {item("Rasterize layer", () => {
              smart.rasterize(layer.id);
            })}
          </>
        ) : (
          <>
            {item(
              "Convert to smart object",
              () => {
                smart.convert(layer.id);
              },
              !plain,
            )}
            {item(
              "Filter gallery…",
              () => {
                smart.filters(layer.id, null);
              },
              !plain,
            )}
            {(layer.text ?? layer.shape ?? layer.fillLayer) &&
              item("Rasterize layer", () => {
                smart.rasterize(layer.id);
              })}
          </>
        )}
        <ContextMenu.Separator className={menuSeparator} />
        {item(
          "Layer style…",
          () => {
            styles.open(layer.id);
          },
          !styleable,
        )}
        {item(
          "Copy layer style",
          () => {
            styles.copy(layer);
          },
          !hasStyle,
        )}
        {item(
          "Paste layer style",
          () => {
            styles.paste(layer);
          },
          !styleable || copied === null,
        )}
        {item(
          layer.style?.hidden ? "Show layer style" : "Hide layer style",
          () => {
            styles.toggleHidden(layer);
          },
          !hasStyle,
        )}
        {item(
          "Clear layer style",
          () => {
            styles.clear(layer);
          },
          !hasStyle,
        )}
        {vector && (
          <>
            <ContextMenu.Separator className={menuSeparator} />
            {item(vector.enabled ? "Turn off vector mask" : "Turn on vector mask", () => {
              command("image.vector_mask.set", {
                id: layer.id,
                mask: { ...vector, enabled: !vector.enabled },
              });
            })}
            {item("Invert vector mask", () => {
              command("image.vector_mask.set", {
                id: layer.id,
                mask: { ...vector, invert: !vector.invert },
              });
            })}
            {item("Delete vector mask", () => {
              command("image.vector_mask.set", { id: layer.id, mask: null });
            })}
          </>
        )}
      </ContextMenu.Content>
    </ContextMenu.Portal>
  );
}

/** a percentage with a slider underneath, for opacity and fill */
function Percent({
  label,
  value,
  onChange,
  onCommit,
}: {
  label: string;
  value: number | undefined;
  onChange: (v: number) => void;
  onCommit: () => void;
}) {
  const shown = Math.round((value ?? 1) * 100);
  return (
    <label className="flex items-center gap-1 text-2xs text-fg-subtle">
      {label}
      <input
        type="range"
        min={0}
        max={100}
        value={shown}
        disabled={value === undefined}
        aria-label={label}
        onChange={(e) => {
          onChange(Number(e.target.value) / 100);
        }}
        onPointerUp={onCommit}
        onKeyUp={onCommit}
        className="w-16 accent-(--accent)"
      />
      <span className="w-8 text-right text-xs text-fg tabular-nums">{`${String(shown)}%`}</span>
    </label>
  );
}
