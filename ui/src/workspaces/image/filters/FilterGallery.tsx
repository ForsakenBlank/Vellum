import { Search, Sparkles, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";

import type { FilterEntry } from "../../../bindings/FilterEntry";
import type { FilterPreview } from "../../../bindings/FilterPreview";
import type { LayerState } from "../../../bindings/LayerState";
import type { NodeCatalogue } from "../../../bindings/NodeCatalogue";
import type { SmartFilter } from "../../../bindings/SmartFilter";
import { Button, IconButton } from "../../../components/Button";
import { Switch } from "../../../components/Switch";
import { ipc } from "../../../lib/ipc";
import { ControlList } from "../adjust/ControlList";
import type { Params } from "../adjust/controls";
import type { Thumb } from "../geometry";
import {
  categoriesOf,
  changedSettings,
  controlsFor,
  entryById,
  galleryEntries,
  parseFilterThumbnails,
  placePoints,
  thumbnailBatches,
  visibleEntries,
} from "./filterList";

const THUMB = 96;

function FilterThumb({ thumb, label }: { thumb: Thumb | null | undefined; label: string }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const c = ref.current;
    if (!c || !thumb) return;
    c.width = thumb.width;
    c.height = thumb.height;
    c.getContext("2d")?.putImageData(new ImageData(thumb.pixels, thumb.width, thumb.height), 0, 0);
  }, [thumb]);
  return (
    <span className="checker flex aspect-square w-full items-center justify-center overflow-hidden rounded-sm border border-line">
      {thumb ? (
        <canvas ref={ref} aria-label={label} className="max-h-full max-w-full object-contain" />
      ) : (
        <span
          aria-hidden
          className={`size-full ${thumb === null ? "bg-pressed" : "animate-pulse bg-elevated"}`}
        />
      )}
    </span>
  );
}

/** the filter gallery. like camera raw it takes over the side panels while it is open, so
 * the picture stays on screen and shows the filter live. nothing reaches the document
 * until ok, which is one step in the history, and cancel leaves it as it was. with `edit`
 * it reopens a smart filter that is already on a smart object, without the grid. */
export function FilterGallery({
  doc,
  layer,
  catalogue,
  edit,
  initial,
  fail,
  onPreview,
  onClose,
}: {
  doc: string;
  layer: LayerState;
  catalogue: NodeCatalogue;
  edit?: SmartFilter | undefined;
  /** the entry to start on, when the gallery is opened from a filter's own command */
  initial?: string | undefined;
  fail: (err: unknown) => void;
  onPreview: (preview: FilterPreview | null) => void;
  onClose: () => void;
}) {
  const entries = useMemo(() => galleryEntries(catalogue), [catalogue]);
  const categories = useMemo(() => categoriesOf(entries), [entries]);
  const [category, setCategory] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const shown = useMemo(() => visibleEntries(entries, category, query), [entries, category, query]);
  const [pick, setPick] = useState<string | null>(edit?.entry ?? initial ?? null);
  const [edits, setEdits] = useState<Params>({});
  const [live, setLive] = useState(true);
  const [split, setSplit] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);
  const [thumbs, setThumbs] = useState<ReadonlyMap<string, Thumb | null>>(new Map());

  // the filter being set up: the one picked, or else the first in the grid
  const entry: FilterEntry | undefined =
    entryById(catalogue, pick ?? "") ?? (edit ? undefined : shown[0]);
  const kind = edit?.kind ?? entry?.kind ?? "";
  const controls = useMemo(() => controlsFor(catalogue, kind), [catalogue, kind]);
  const base = useMemo<Params>(() => edit?.params ?? entry?.params ?? {}, [edit, entry]);
  const settings = useMemo(
    () => placePoints(controls, { ...base, ...edits }, layer.bounds),
    [controls, base, edits, layer.bounds],
  );
  const info = catalogue.nodes.find((n) => n.id === kind);
  const title = edit ? (entry?.title ?? edit.entry) : (entry?.title ?? "Pick a filter");

  // the canvas shows the filter while its settings change
  useEffect(() => {
    if (!live || !kind) {
      onPreview(null);
      return;
    }
    onPreview({
      layer: layer.id,
      kind,
      params: settings,
      split: edit ? null : split,
      replace: edit?.id ?? null,
    });
  }, [live, kind, settings, split, edit, layer.id, onPreview]);
  useEffect(
    () => () => {
      onPreview(null);
    },
    [onPreview],
  );

  // a thumbnail of the layer with each filter on it, the first rows first
  useEffect(() => {
    if (edit) return;
    let stale = false;
    // a function, so the checks after each await are not narrowed away
    const gone = () => stale;
    const run = async () => {
      for (const batch of thumbnailBatches(entries)) {
        if (gone()) return;
        try {
          const buffer = await ipc.imageFilterThumbnails(
            doc,
            batch.map((e) => ({ entry: e.id, params: {} })),
            THUMB,
          );
          if (gone()) return;
          const pictures = parseFilterThumbnails(buffer);
          setThumbs((old) => {
            const next = new Map(old);
            batch.forEach((e, i) => next.set(e.id, pictures[i] ?? null));
            return next;
          });
        } catch {
          // a batch that cannot be drawn leaves its tiles blank; the filters still work
          if (gone()) return;
          setThumbs((old) => {
            const next = new Map(old);
            for (const e of batch) next.set(e.id, null);
            return next;
          });
        }
      }
    };
    void run();
    return () => {
      stale = true;
    };
  }, [doc, entries, edit]);

  // the picked filter's own tile follows its settings, a moment after they stop changing
  const pickedId = entry?.id;
  useEffect(() => {
    if (edit || !pickedId) return;
    let stale = false;
    const timer = window.setTimeout(() => {
      ipc
        .imageFilterThumbnails(doc, [{ entry: pickedId, params: edits }], THUMB)
        .then((buffer) => {
          if (stale) return;
          const picture = parseFilterThumbnails(buffer)[0];
          setThumbs((old) => new Map(old).set(pickedId, picture ?? null));
        })
        .catch(() => undefined);
    }, 250);
    return () => {
      stale = true;
      window.clearTimeout(timer);
    };
  }, [doc, edit, pickedId, edits]);

  const choose = (id: string) => {
    setPick(id);
    setEdits({});
  };
  const changed = Object.keys(edits).length > 0;

  const finish = (work: Promise<unknown>) => {
    setBusy(true);
    work
      .then(() => {
        onClose();
      })
      .catch((err: unknown) => {
        setBusy(false);
        fail(err);
      });
  };
  const apply = () => {
    if (busy) return;
    if (edit) {
      finish(
        ipc.imageCommand(doc, "image.smart.filter.set", {
          id: layer.id,
          filter: edit.id,
          params: edits,
        }),
      );
    } else if (entry) {
      finish(
        ipc.imageCommand(doc, "image.filter.apply", {
          entry: entry.id,
          params: changedSettings(entry, settings),
        }),
      );
    }
  };
  const asSmartFilter = () => {
    if (busy || !entry) return;
    const params = changedSettings(entry, settings);
    finish(
      ipc.imageCommand(doc, "image.smart.convert", { id: layer.id }).then(() =>
        ipc.imageCommand(doc, "image.smart.filter.add", {
          id: layer.id,
          entry: entry.id,
          params,
        }),
      ),
    );
  };

  const smart = layer.smart !== null;
  const canApply = edit ? changed : entry !== undefined;

  return (
    <div
      role="dialog"
      aria-label={edit ? "Smart filter" : "Filter gallery"}
      aria-modal="false"
      data-testid="filter-gallery"
      className="flex h-full min-h-0 w-[26rem] shrink-0 flex-col border-l border-line bg-panel"
      onKeyDown={(e) => {
        const typing = (e.target as HTMLElement).matches("input, select, textarea");
        if (e.key === "Escape") {
          onClose();
        } else if (e.key === "Enter" && !typing && canApply) {
          apply();
        }
      }}
    >
      <header className="flex items-center gap-2 border-b border-line px-3 py-2">
        <Sparkles className="size-4 text-accent-text" />
        <div className="min-w-0 flex-1">
          <h2 className="text-sm font-semibold">{edit ? title : "Filter gallery"}</h2>
          <p className="truncate text-2xs text-fg-muted">
            {edit ? `smart filter on ${layer.name}` : `on ${layer.name}`}
          </p>
        </div>
        <IconButton
          size="sm"
          label="Close without changing the picture"
          icon={<X className="size-4" />}
          onClick={onClose}
        />
      </header>

      {!edit && (
        <>
          <div className="flex flex-col gap-1.5 border-b border-line px-3 py-2">
            <label className="flex h-(--row-sm) items-center gap-1.5 rounded-md border border-line bg-raised px-1.5 focus-within:border-accent-line">
              <Search className="size-3.5 text-fg-subtle" />
              <input
                value={query}
                onChange={(e) => {
                  setQuery(e.target.value);
                }}
                placeholder="Search filters"
                aria-label="Search filters"
                className="min-w-0 flex-1 bg-transparent text-xs outline-none placeholder:text-fg-subtle"
              />
            </label>
            <div role="radiogroup" aria-label="Filter categories" className="flex flex-wrap gap-1">
              {[
                { name: null, label: "All" },
                ...categories.map((c) => ({ name: c.name, label: c.name })),
              ].map((c) => (
                <button
                  key={c.label}
                  type="button"
                  role="radio"
                  aria-checked={category === c.name && !query.trim()}
                  onClick={() => {
                    setCategory(c.name);
                    setQuery("");
                  }}
                  className={`h-6 rounded-full border px-2 text-2xs transition-colors ${category === c.name && !query.trim() ? "border-accent-line bg-accent-soft text-fg" : "border-line text-fg-muted hover:bg-elevated hover:text-fg"}`}
                >
                  {c.label}
                </button>
              ))}
            </div>
          </div>
          <div
            role="listbox"
            aria-label="Filters"
            className="grid min-h-24 flex-1 grid-cols-4 content-start gap-1.5 overflow-y-auto px-3 py-2"
          >
            {shown.length === 0 && (
              <p className="col-span-4 py-6 text-center text-xs text-fg-subtle">
                No filter matches.
              </p>
            )}
            {shown.map((e) => {
              const selected = e.id === entry?.id;
              return (
                <button
                  key={e.id}
                  type="button"
                  role="option"
                  aria-selected={selected}
                  data-testid={`filter-${e.id}`}
                  title={e.title}
                  onClick={() => {
                    choose(e.id);
                  }}
                  onDoubleClick={() => {
                    choose(e.id);
                    if (!busy) {
                      finish(
                        ipc.imageCommand(doc, "image.filter.apply", { entry: e.id, params: {} }),
                      );
                    }
                  }}
                  className={`flex min-w-0 flex-col gap-0.5 rounded-md p-1 text-left ${selected ? "bg-accent-soft ring-1 ring-accent" : "hover:bg-elevated"}`}
                >
                  <FilterThumb thumb={thumbs.get(e.id)} label={`${e.title} preview`} />
                  <span className="truncate text-2xs">{e.title}</span>
                </button>
              );
            })}
          </div>
        </>
      )}

      <section
        aria-label="Filter settings"
        data-testid="filter-settings"
        className={`flex min-h-0 flex-col gap-2 overflow-y-auto border-t border-line px-3 py-2 ${edit ? "flex-1" : "max-h-[42%] shrink-0"}`}
      >
        <div>
          <h3 className="text-xs font-semibold">{title}</h3>
          {info && <p className="text-2xs text-fg-muted">{info.description}</p>}
        </div>
        {controls.length > 0 ? (
          <ControlList
            controls={controls}
            params={settings}
            onPatch={(patch) => {
              setEdits((e) => ({ ...e, ...patch }));
            }}
          />
        ) : (
          <p className="text-xs text-fg-subtle">
            {kind ? "This filter has no settings." : "Pick a filter to see its settings."}
          </p>
        )}
      </section>

      <div className="flex flex-col gap-1.5 border-t border-line px-3 py-2">
        <label className="flex items-center justify-between gap-2 text-xs">
          Preview on the picture
          <Switch label="Preview on the picture" checked={live} onCheckedChange={setLive} />
        </label>
        {!edit && live && (
          <label className="flex items-center justify-between gap-2 text-xs">
            Before and after
            <Switch
              label="Before and after"
              checked={split !== null}
              onCheckedChange={(on) => {
                setSplit(on ? 0.5 : null);
              }}
            />
          </label>
        )}
        {split !== null && !edit && live && (
          <input
            type="range"
            min={5}
            max={95}
            value={Math.round(split * 100)}
            aria-label="Where the split falls across the picture"
            onChange={(e) => {
              setSplit(Number(e.target.value) / 100);
            }}
            className="h-4 w-full accent-(--accent)"
          />
        )}
      </div>

      <footer className="flex flex-wrap items-center justify-end gap-1.5 border-t border-line bg-canvas/40 px-3 py-2.5">
        <Button
          size="sm"
          variant="ghost"
          tooltip="Put every setting back to what the filter starts with"
          disabled={!changed}
          onClick={() => {
            setEdits({});
          }}
        >
          Reset
        </Button>
        <span className="flex-1" />
        <Button size="sm" tooltip="Close without changing the picture" onClick={onClose}>
          Cancel
        </Button>
        {!edit && !smart && (
          <Button
            size="sm"
            tooltip="Turn the layer into a smart object first, so the filter stays editable"
            disabled={!entry || busy}
            onClick={asSmartFilter}
          >
            As smart filter
          </Button>
        )}
        <Button
          size="sm"
          variant="primary"
          tooltip={
            edit
              ? "Keep these settings"
              : smart
                ? "Add this as a smart filter you can edit later"
                : "Run the filter on the layer (inside the selection, if there is one)"
          }
          disabled={!canApply || busy}
          onClick={apply}
        >
          OK
        </Button>
      </footer>
    </div>
  );
}
