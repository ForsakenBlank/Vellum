import { BookType, Download, LoaderCircle, Star, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";

import type { FontPreview } from "../../../bindings/FontPreview";
import type { GoogleFont } from "../../../bindings/GoogleFont";
import type { ImageState } from "../../../bindings/ImageState";
import type { JobId } from "../../../bindings/JobId";
import { Button, IconButton } from "../../../components/Button";
import { ipc } from "../../../lib/ipc";
import { useJobs } from "../../../state/jobs";
import { applyText, useTextTarget } from "./textTarget";
import {
  GENERIC_FAMILIES,
  matchesSearch,
  nearestStyle,
  previewKey,
  resetPreviews,
  useFonts,
} from "./fonts";

// the font browser. like camera raw it takes over the side panels, so the text on the
// canvas changes as fonts are picked. installed fonts are listed drawn in their own face;
// google fonts can be downloaded as a job and are then installed like any other.

type Tab = "installed" | "google";
type Filter = "all" | "favourites" | "recent" | "variable" | "downloaded";

const FILTERS: [Filter, string][] = [
  ["all", "All"],
  ["favourites", "Favourites"],
  ["recent", "Recent"],
  ["variable", "Variable"],
  ["downloaded", "Downloaded"],
];

const PAGE = 80;

/** asks for previews in small batches as rows scroll into view */
function usePreviewQueue(sample: string) {
  const previewsFor = useFonts((s) => s.previewsFor);
  const queue = useRef(new Set<string>());
  const timer = useRef<number | null>(null);
  return (family: string) => {
    queue.current.add(family);
    if (timer.current !== null) return;
    timer.current = window.setTimeout(() => {
      timer.current = null;
      const batch = [...queue.current].slice(0, 24);
      for (const f of batch) queue.current.delete(f);
      previewsFor(batch, sample);
      if (queue.current.size > 0) {
        const rest = [...queue.current];
        queue.current.clear();
        window.setTimeout(() => {
          previewsFor(rest, sample);
        }, 60);
      }
    }, 40);
  };
}

function PreviewImage({
  family,
  sample,
  ask,
}: {
  family: string;
  sample: string;
  ask: (family: string) => void;
}) {
  const preview = useFonts((s) => s.previews[previewKey(family, sample)]);
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const el = canvas.current;
    if (!el || preview !== undefined) return;
    const seen = new IntersectionObserver((entries) => {
      if (entries.some((e) => e.isIntersecting)) {
        ask(family);
        seen.disconnect();
      }
    });
    seen.observe(el);
    return () => {
      seen.disconnect();
    };
  }, [family, preview, ask]);
  useEffect(() => {
    const el = canvas.current;
    if (!el || !preview) return;
    draw(el, preview);
  }, [preview]);
  if (preview === null) {
    return <span className="text-2xs text-fg-subtle">No preview</span>;
  }
  return (
    <canvas
      ref={canvas}
      aria-hidden
      className="h-[18px] max-w-full object-contain object-left"
      width={preview?.width ?? 1}
      height={preview?.height ?? 1}
    />
  );
}

function draw(el: HTMLCanvasElement, p: FontPreview) {
  const g = el.getContext("2d");
  if (!g || p.width === 0 || p.height === 0) return;
  // the engine draws white text; the ui's own text colour suits light and dark themes
  const colour = getComputedStyle(el).color.match(/\d+/g)?.map(Number) ?? [230, 230, 230];
  const data = new ImageData(p.width, p.height);
  for (let i = 0; i < p.width * p.height; i++) {
    data.data[i * 4] = colour[0] ?? 230;
    data.data[i * 4 + 1] = colour[1] ?? 230;
    data.data[i * 4 + 2] = colour[2] ?? 230;
    data.data[i * 4 + 3] = p.pixels[i * 4 + 3] ?? 0;
  }
  g.putImageData(data, 0, 0);
}

export function FontBrowser({
  doc,
  state,
  fail,
  onClose,
}: {
  doc: string;
  state: ImageState;
  fail: (err: unknown) => void;
  onClose: () => void;
}) {
  const target = useTextTarget(doc, state);
  const fonts = useFonts();
  const jobs = useJobs((s) => s.jobs);
  const [tab, setTab] = useState<Tab>("installed");
  const [filter, setFilter] = useState<Filter>("all");
  const [category, setCategory] = useState("All");
  const [query, setQuery] = useState("");
  const [limit, setLimit] = useState(PAGE);
  const firstLine = target.text?.text.split("\n")[0]?.trim().slice(0, 32) ?? "";
  const [sample, setSample] = useState(firstLine || "The quick brown fox");
  const [downloads, setDownloads] = useState<Record<string, JobId>>({});
  const ask = usePreviewQueue(sample);

  const { load, loadGoogle } = fonts;
  useEffect(() => {
    void load();
  }, [load]);
  useEffect(() => {
    if (tab === "google") void loadGoogle();
  }, [tab, loadGoogle]);

  // a finished download installs the family: list and previews start over
  const finished = Object.entries(downloads).filter(([, id]) => jobs[id]?.state === "completed");
  const finishedKey = finished.map(([f]) => f).join("|");
  useEffect(() => {
    if (!finishedKey) return;
    resetPreviews();
    void load(true);
  }, [finishedKey, load]);

  const current = target.style.font.family;
  const use = (name: string) => {
    const family = fonts.families?.find((f) => f.name === name);
    const style = nearestStyle(family, target.style.font.weight, target.style.font.italic);
    applyText(
      doc,
      target,
      { font: { family: name, weight: style.weight, italic: style.italic }, variations: {} },
      fail,
    );
    fonts.noteRecent(name);
  };

  const installed = useMemo(() => {
    const all = [
      ...GENERIC_FAMILIES.map((name) => ({
        name,
        styles: [],
        axes: [],
        features: [],
        downloaded: false,
      })),
      ...(fonts.families ?? []),
    ];
    const byName = new Map(all.map((f) => [f.name, f]));
    let list = all;
    if (filter === "favourites") list = all.filter((f) => fonts.favourites.includes(f.name));
    if (filter === "recent") {
      list = fonts.recent.flatMap((name) => {
        const f = byName.get(name);
        return f ? [f] : [];
      });
    }
    if (filter === "variable") list = all.filter((f) => f.axes.length > 0);
    if (filter === "downloaded") list = all.filter((f) => f.downloaded);
    return list.filter((f) => matchesSearch(f.name, query));
  }, [fonts.families, fonts.favourites, fonts.recent, filter, query]);

  const installedNames = useMemo(
    () => new Set((fonts.families ?? []).map((f) => f.name.toLowerCase())),
    [fonts.families],
  );
  const categories = useMemo(
    () =>
      ["All", ...new Set((fonts.google ?? []).map((g) => g.category))].sort((a, b) =>
        a === "All" ? -1 : b === "All" ? 1 : a.localeCompare(b),
      ),
    [fonts.google],
  );
  const google = useMemo(
    () =>
      (fonts.google ?? []).filter(
        (g) => (category === "All" || g.category === category) && matchesSearch(g.family, query),
      ),
    [fonts.google, category, query],
  );

  const download = (font: GoogleFont) => {
    ipc
      .imageDownloadFont(font)
      .then((id) => {
        setDownloads((d) => ({ ...d, [font.family]: id }));
      })
      .catch(fail);
  };

  return (
    <div
      role="dialog"
      aria-label="Fonts"
      aria-modal="false"
      data-testid="font-browser"
      className="flex h-full min-h-0 w-80 shrink-0 flex-col border-l border-line bg-panel"
      onKeyDown={(e) => {
        if (e.key === "Escape") onClose();
      }}
    >
      <header className="flex items-center gap-2 border-b border-line px-3 py-2">
        <BookType className="size-4 text-accent-text" />
        <div className="min-w-0 flex-1">
          <h2 className="text-sm font-semibold">Fonts</h2>
          <p className="truncate text-2xs text-fg-muted">
            {target.kind === "defaults" ? "For new text" : `Now ${current}`}
          </p>
        </div>
        <IconButton
          size="sm"
          label="Close the font browser"
          icon={<X className="size-4" />}
          onClick={onClose}
        />
      </header>
      <div className="flex flex-col gap-2 border-b border-line p-3">
        <div
          role="tablist"
          aria-label="Where fonts come from"
          className="flex rounded-md border border-line bg-raised p-0.5"
        >
          {(
            [
              ["installed", "Installed"],
              ["google", "Google Fonts"],
            ] as const
          ).map(([id, label]) => (
            <button
              key={id}
              type="button"
              role="tab"
              aria-selected={tab === id}
              onClick={() => {
                setTab(id);
                setLimit(PAGE);
              }}
              className={`h-6 flex-1 rounded-sm text-xs ${tab === id ? "bg-accent-soft text-accent-text" : "text-fg-muted hover:text-fg"}`}
            >
              {label}
            </button>
          ))}
        </div>
        <input
          type="search"
          aria-label="Search fonts"
          placeholder="Search fonts"
          value={query}
          onChange={(e) => {
            setQuery(e.target.value);
            setLimit(PAGE);
          }}
          className="h-7 rounded-md border border-line bg-raised px-2 text-xs text-fg"
        />
        {tab === "installed" ? (
          <>
            <input
              type="text"
              aria-label="Preview text"
              value={sample}
              onChange={(e) => {
                setSample(e.target.value || " ");
              }}
              className="h-7 rounded-md border border-line bg-raised px-2 text-xs text-fg"
            />
            <div role="radiogroup" aria-label="Show" className="flex flex-wrap gap-1">
              {FILTERS.map(([id, label]) => (
                <button
                  key={id}
                  type="button"
                  role="radio"
                  aria-checked={filter === id}
                  onClick={() => {
                    setFilter(id);
                  }}
                  className={`h-5 rounded-full border px-2 text-2xs ${filter === id ? "border-accent bg-accent-soft text-accent-text" : "border-line text-fg-muted hover:text-fg"}`}
                >
                  {label}
                </button>
              ))}
            </div>
          </>
        ) : (
          <select
            aria-label="Category"
            value={category}
            onChange={(e) => {
              setCategory(e.target.value);
            }}
            className="h-7 rounded-md border border-line bg-raised px-1 text-xs text-fg"
          >
            {categories.map((c) => (
              <option key={c} value={c}>
                {c}
              </option>
            ))}
          </select>
        )}
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto">
        {tab === "installed" ? (
          fonts.error ? (
            <p className="p-3 text-xs text-danger">
              The font list could not be read: {fonts.error}
            </p>
          ) : !fonts.families ? (
            <p className="p-3 text-xs text-fg-muted">Looking for fonts…</p>
          ) : installed.length === 0 ? (
            <p className="p-3 text-xs text-fg-muted">
              {filter === "favourites"
                ? "No favourites yet. Star a font to keep it here."
                : filter === "recent"
                  ? "Fonts you pick show here."
                  : "No fonts match."}
            </p>
          ) : (
            <ul aria-label="Installed fonts" className="flex flex-col">
              {installed.slice(0, limit).map((f) => {
                const fav = fonts.favourites.includes(f.name);
                return (
                  <li
                    key={f.name}
                    className={`flex items-center gap-1 border-b border-line/50 pr-1 ${f.name === current ? "bg-accent-soft" : "hover:bg-elevated"}`}
                  >
                    <button
                      type="button"
                      aria-label={`Use ${f.name}`}
                      aria-current={f.name === current || undefined}
                      onClick={() => {
                        use(f.name);
                      }}
                      className="flex min-w-0 flex-1 flex-col items-start gap-0.5 px-3 py-1.5 text-left"
                    >
                      <span className="flex w-full items-center gap-1 text-2xs text-fg-subtle">
                        <span className="truncate">{f.name}</span>
                        {f.axes.length > 0 && (
                          <span className="rounded-sm border border-line px-1 text-[10px]">
                            Variable
                          </span>
                        )}
                        {f.styles.length > 1 && <span>{`${String(f.styles.length)} styles`}</span>}
                      </span>
                      <span className="text-fg">
                        <PreviewImage family={f.name} sample={sample} ask={ask} />
                      </span>
                    </button>
                    <IconButton
                      size="sm"
                      label={
                        fav ? `Remove ${f.name} from favourites` : `Add ${f.name} to favourites`
                      }
                      active={fav}
                      icon={<Star className={`size-3.5 ${fav ? "fill-current" : ""}`} />}
                      onClick={() => {
                        fonts.toggleFavourite(f.name);
                      }}
                    />
                  </li>
                );
              })}
            </ul>
          )
        ) : fonts.googleError ? (
          <div className="flex flex-col gap-2 p-3">
            <p className="text-xs text-danger">{fonts.googleError}</p>
            <Button
              size="sm"
              tooltip="Ask Google Fonts for the list again"
              onClick={() => {
                useFonts.setState({ googleError: null });
                void loadGoogle();
              }}
            >
              Try again
            </Button>
          </div>
        ) : !fonts.google ? (
          <p className="flex items-center gap-2 p-3 text-xs text-fg-muted">
            <LoaderCircle className="size-3.5 animate-spin" /> Getting the Google Fonts list…
          </p>
        ) : (
          <ul aria-label="Google Fonts" className="flex flex-col">
            {google.slice(0, limit).map((g) => {
              const have = installedNames.has(g.family.toLowerCase());
              const job = downloads[g.family];
              const snap = job === undefined ? undefined : jobs[job];
              const busy =
                snap !== undefined && !["completed", "failed", "cancelled"].includes(snap.state);
              return (
                <li
                  key={g.family}
                  className="flex items-center gap-2 border-b border-line/50 px-3 py-1.5"
                >
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-xs text-fg">{g.family}</p>
                    <p className="truncate text-2xs text-fg-subtle">
                      {`${g.category} · ${String(g.variants.length)} styles`}
                      {snap?.state === "failed" ? ` · ${snap.error ?? "Download failed"}` : ""}
                    </p>
                  </div>
                  {have ? (
                    <Button
                      size="sm"
                      variant="ghost"
                      tooltip={`Use ${g.family}`}
                      onClick={() => {
                        use(
                          fonts.families?.find(
                            (f) => f.name.toLowerCase() === g.family.toLowerCase(),
                          )?.name ?? g.family,
                        );
                      }}
                    >
                      Use
                    </Button>
                  ) : (
                    <Button
                      size="sm"
                      tooltip={`Download ${g.family} into Vellum's font folder. It runs in the jobs panel`}
                      disabled={busy}
                      icon={
                        busy ? (
                          <LoaderCircle className="size-3.5 animate-spin" />
                        ) : (
                          <Download className="size-3.5" />
                        )
                      }
                      onClick={() => {
                        download(g);
                      }}
                    >
                      {busy ? `${String(Math.round((snap.progress ?? 0) * 100))}%` : "Download"}
                    </Button>
                  )}
                </li>
              );
            })}
          </ul>
        )}
        {(tab === "installed" ? installed.length : google.length) > limit && (
          <div className="p-3">
            <Button
              size="sm"
              className="w-full"
              tooltip="List more fonts"
              onClick={() => {
                setLimit((l) => l + PAGE);
              }}
            >
              Show more
            </Button>
          </div>
        )}
      </div>
    </div>
  );
}
