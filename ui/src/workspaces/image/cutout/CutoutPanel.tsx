import {
  Brush,
  Eraser,
  Image as ImageIcon,
  type LucideIcon,
  PaintBucket,
  RefreshCw,
  Square,
  WandSparkles,
  Waves,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import type { CutoutBackground } from "../../../bindings/CutoutBackground";
import type { CutoutBrush } from "../../../bindings/CutoutBrush";
import type { CutoutPreview } from "../../../bindings/CutoutPreview";
import type { CutoutQuality } from "../../../bindings/CutoutQuality";
import type { CutoutSettings } from "../../../bindings/CutoutSettings";
import type { CutoutView } from "../../../bindings/CutoutView";
import type { LayerState } from "../../../bindings/LayerState";
import type { NodeId } from "../../../bindings/NodeId";
import { Button } from "../../../components/Button";
import { ProgressBar } from "../../../components/ProgressBar";
import { Tooltip } from "../../../components/Tooltip";
import type { ViewportApi, ViewportTool } from "../../../components/viewport/tool";
import { ipc } from "../../../lib/ipc";
import { isEditable } from "../../../lib/keys";
import { fileName } from "../../../lib/routing";
import { useJobs } from "../../../state/jobs";
import { useUi } from "../../../state/ui";
import { stepSize } from "../geometry";
import { LookStatus } from "../objects/LookStatus";
import { useLook } from "../objects/useLook";
import { pickPicture } from "../smart/smartObjects";
import { ColorField, Section, Slide } from "../style/StyleControls";
import { useLive } from "../warp/useLive";
import { WarpPanel } from "../warp/WarpPanel";
import {
  type BackgroundKind,
  type ShadowKind,
  VIEWS,
  brushFor,
  nextView,
  paintableView,
  phaseOf,
  runningJob,
  startBackground,
  startShadow,
} from "./cutoutModel";
import { useCutout } from "./cutoutStore";
import { cutoutTool } from "./cutoutTool";
import { useSettings } from "./settingsQueue";

const BACKGROUNDS: { id: BackgroundKind; label: string; tip: string; icon: LucideIcon }[] = [
  { id: "transparent", label: "None", tip: "See through, or whatever is below", icon: Square },
  { id: "color", label: "Colour", tip: "One flat colour", icon: PaintBucket },
  { id: "blur", label: "Blur", tip: "The photo's own background, out of focus", icon: Waves },
  { id: "picture", label: "Picture", tip: "Pick a picture to put behind", icon: ImageIcon },
];

const SHADOWS: { id: ShadowKind; label: string; tip: string }[] = [
  { id: "remove", label: "Remove", tip: "No shadow at all" },
  {
    id: "keep",
    label: "Keep",
    tip: "Bring back the shadow from the photo. Works best on plain backgrounds",
  },
  { id: "drop", label: "Add", tip: "A new drop shadow, kept as the layer's style" },
];

const QUALITIES: { id: CutoutQuality; label: string; tip: string }[] = [
  {
    id: "best",
    label: "Best",
    tip: "BiRefNet: the cleanest edges. A 973 MB download the first time",
  },
  {
    id: "fast",
    label: "Faster",
    tip: "BiRefNet Lite: quicker, with softer hair. A 224 MB download the first time",
  },
];

/** one row of choices where exactly one is on */
function Choice<T extends string>({
  label,
  value,
  options,
  onPick,
  disabled = false,
}: {
  label: string;
  value: T | null;
  options: { id: T; label: string; tip: string; icon?: LucideIcon; shortcut?: string }[];
  onPick: (id: T) => void;
  disabled?: boolean;
}) {
  const tall = options.some((o) => o.icon);
  return (
    <div
      role="radiogroup"
      aria-label={label}
      className="flex gap-0.5 rounded-lg border border-line bg-raised p-0.5"
    >
      {options.map((o) => (
        <Tooltip key={o.id} text={o.tip} shortcut={o.shortcut}>
          <button
            type="button"
            role="radio"
            aria-checked={value === o.id}
            disabled={disabled}
            onClick={() => {
              onPick(o.id);
            }}
            className={`flex min-w-0 flex-1 flex-col items-center justify-center gap-0.5 rounded-md px-1 text-2xs transition-colors duration-(--motion-fast) disabled:opacity-40 ${tall ? "h-11" : "h-7"} ${value === o.id ? "bg-accent-soft font-medium text-accent-text" : "text-fg-muted hover:bg-elevated hover:text-fg"}`}
          >
            {o.icon && <o.icon className="size-4" strokeWidth={1.7} />}
            <span className="max-w-full truncate">{o.label}</span>
          </button>
        </Tooltip>
      ))}
    </div>
  );
}

/**
 * the remove background mode. it finds the subject as soon as it opens, then lets the
 * person decide what stays: brushes on the mask, the edge, a new background and a shadow.
 * every change is an ordinary step on the layer's mask, so undo works all along and
 * closing the panel never loses anything.
 */
export function CutoutPanel({
  doc,
  layer,
  view,
  fail,
  onTool,
  onPreview,
  onClose,
}: {
  doc: string;
  layer: LayerState;
  view: ViewportApi | null;
  fail: (err: unknown) => void;
  onTool: (tool: ViewportTool | null) => void;
  onPreview: (preview: CutoutPreview | null) => void;
  onClose: () => void;
}) {
  const id = layer.id;
  const cutout = layer.mask?.cutout ?? null;
  const options = useCutout();
  const { set } = options;
  const size = options.size ?? brushFor(layer.bounds);

  // the job finding the subject: one this panel started, or one still running from before
  const [mine, setMine] = useState<number | null>(null);
  const [refused, setRefused] = useState<string | null>(null);
  const job = useJobs((s) => (mine === null ? runningJob(s.jobs, doc) : s.jobs[mine]));
  const phase = refused ? ({ kind: "failed", error: refused } as const) : phaseOf(cutout, job);
  const working = phase.kind === "working";
  const ready = cutout !== null && !working;

  const find = useCallback(
    (quality: CutoutQuality) => {
      ipc
        .imageRemoveBackground(doc, id, quality)
        .then((started) => {
          setRefused(null);
          setMine(started);
        })
        .catch((err: unknown) => {
          setRefused(String(err));
        });
    },
    [doc, id],
  );

  // where the picture was when the mode opened, for cancel
  const opened = useRef<Promise<NodeId> | null>(null);
  const begun = useRef(false);
  useEffect(() => {
    if (begun.current) return;
    begun.current = true;
    opened.current = ipc.documentHistory(doc).then((h) => h.current);
    opened.current.catch(() => undefined);
    // one click: a layer that is not cut out yet is cut out straight away
    if (!cutout && !runningJob(useJobs.getState().jobs, doc)) find(options.quality);
    // only when the mode opens
  }, [doc, cutout, find, options.quality]);

  const { values, change } = useSettings<CutoutSettings>(
    cutout?.settings ?? null,
    (next) => ipc.imageCutoutSet(doc, id, next),
    fail,
  );

  const color = options.viewColor;
  useEffect(() => {
    onPreview({ layer: id, view: options.view, color });
  }, [onPreview, id, options.view, color]);
  useEffect(
    () => () => {
      onPreview(null);
    },
    [onPreview],
  );

  const show = useCallback(
    (next: CutoutView) => {
      set({ view: next });
    },
    [set],
  );

  // what the brush reads at every press
  const brush: CutoutBrush = useMemo(
    () => ({ keep: options.keep, size, hardness: options.hardness }),
    [options.keep, size, options.hardness],
  );
  const clicking = options.touch === "objects";
  const look = useLook(doc, id, clicking && ready, layer);
  const looked = look.phase.kind === "ready";
  const { again } = look;
  const live = useLive({ brush, ready, clicking, looked, again });
  useEffect(() => {
    live.set({ brush, ready, clicking, looked, again });
    view?.redraw();
  }, [live, brush, ready, clicking, looked, again, view]);
  const tool = useMemo(
    () =>
      cutoutTool({
        doc,
        layer: id,
        brush: () => live.get().brush,
        ready: () => live.get().ready,
        clicking: () => live.get().clicking,
        looked: () => live.get().looked,
        forgotten: () => {
          live.get().again();
        },
        starting: () => {
          const now = useCutout.getState();
          now.set({ view: paintableView(now.view) });
        },
        fail,
      }),
    [doc, id, live, fail],
  );
  useEffect(() => {
    onTool(tool);
    return () => {
      onTool(null);
    };
  }, [tool, onTool]);

  const cancelJob = () => {
    if (job) ipc.cancelJob(job.id).catch(fail);
  };
  const cancel = useCallback(() => {
    const undo = async () => {
      if (job && working) await ipc.cancelJob(job.id).catch(() => undefined);
      const start = await opened.current;
      const { current } = await ipc.documentHistory(doc);
      if (start === null || start === current) return;
      await ipc.checkoutHistory(doc, start);
      useUi.getState().toast({
        level: "info",
        title: "Put the picture back as it was",
        action: {
          label: "Bring the cutout back",
          run: () => {
            ipc.checkoutHistory(doc, current).catch(fail);
          },
        },
      });
    };
    undo().catch(fail);
    onClose();
  }, [doc, job, working, fail, onClose]);

  // the mode's own keys work wherever the focus is, and win over the image tools' keys
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey || isEditable(e.target)) return;
      // a dialog, a menu or the palette on top keeps its own keys
      if (document.querySelector('[role="dialog"]:not([aria-modal="false"]), [role="menu"]')) {
        return;
      }
      const now = useCutout.getState();
      const at = now.size ?? size;
      const key = e.key.toLowerCase();
      if (key === "x") now.set({ keep: !now.keep });
      else if (key === "c") now.set({ touch: now.touch === "brush" ? "objects" : "brush" });
      else if (key === "f") now.set({ view: nextView(now.view, e.shiftKey) });
      else if (key === "[") now.set({ size: stepSize(at, -1) });
      else if (key === "]") now.set({ size: stepSize(at, 1) });
      else if (key === "escape") cancel();
      else return;
      e.preventDefault();
      e.stopPropagation();
    };
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
    };
  }, [size, cancel]);

  const setBackground = (background: CutoutBackground) => {
    change({ background });
    // the only view that shows it
    if (background.type !== "transparent") show("result");
  };
  const pickBackground = (kind: BackgroundKind) => {
    if (kind === "picture") {
      pickPicture("Pick a new background")
        .then((path) => {
          if (path) setBackground({ type: "picture", path });
        })
        .catch(fail);
      return;
    }
    if (kind !== values?.background.type) setBackground(startBackground(kind));
  };
  const pickShadow = (kind: ShadowKind) => {
    if (kind === values?.shadow.type) return;
    change({ shadow: startShadow(kind, layer.bounds) });
    // the mask and the original do not show shadows
    if (options.view === "overlay" || options.view === "original") show("result");
  };

  return (
    <WarpPanel
      title="Remove background"
      label="Remove background"
      icon={WandSparkles}
      subtitle={`on ${layer.name}`}
      testId="cutout"
      busy={!ready}
      okLabel="Done"
      okTooltip="Keep the cutout. It stays a layer mask you can open again"
      cancelTooltip="Put the picture back as it was when this opened. Esc"
      onOk={onClose}
      onCancel={cancel}
    >
      {phase.kind === "working" && (
        <div
          role="status"
          className="flex flex-col gap-2 rounded-lg border border-line bg-raised p-3"
        >
          <p className="text-sm font-medium">{phase.message}</p>
          <ProgressBar value={phase.progress} label="Removing the background" />
          <div className="flex items-center justify-between gap-2">
            <p className="text-2xs text-fg-subtle">
              Runs on this computer. Your photo is not sent anywhere.
            </p>
            <Button
              size="sm"
              tooltip="Stop finding the subject"
              disabled={!phase.canCancel || !job}
              onClick={cancelJob}
            >
              Stop
            </Button>
          </div>
        </div>
      )}
      {(phase.kind === "failed" || phase.kind === "empty") && (
        <div
          role={phase.kind === "failed" ? "alert" : "status"}
          className="flex flex-col gap-2 rounded-lg border border-line bg-raised p-3"
        >
          <p className="text-sm">
            {phase.kind === "failed"
              ? phase.error
              : "Nothing is cut out yet. Find the subject, or paint the background away yourself."}
          </p>
          <div className="flex gap-2">
            <Button
              size="sm"
              variant="primary"
              tooltip="Let the model find the subject"
              onClick={() => {
                find(options.quality);
              }}
            >
              {phase.kind === "failed" ? "Try again" : "Find the subject"}
            </Button>
            {!cutout && (
              <Button
                size="sm"
                tooltip="Start with everything kept and use the erase brush"
                onClick={() => {
                  setRefused(null);
                  setMine(null);
                  set({ keep: false });
                  ipc.imageCommand(doc, "image.cutout.start", { id }).catch(fail);
                }}
              >
                Cut out by hand
              </Button>
            )}
          </div>
        </div>
      )}

      <Section title="View">
        <Choice
          label="View"
          value={options.view}
          options={VIEWS.map((v) => ({ ...v, shortcut: "F" }))}
          onPick={show}
        />
        {options.view === "color" && (
          <ColorField
            label="View colour"
            value={[...color, 1]}
            onChange={([r, g, b]) => {
              set({ viewColor: [r, g, b] });
            }}
          />
        )}
      </Section>

      <fieldset disabled={!ready} className="flex flex-col gap-3 disabled:opacity-50">
        <Section title="Touch up">
          <Choice
            label="Touch up with"
            value={options.touch}
            disabled={!ready}
            options={[
              {
                id: "brush",
                label: "Brush",
                tip: "Paint over the parts to change",
                shortcut: "C",
              },
              {
                id: "objects",
                label: "Click objects",
                tip: "Point at an object to see it, and click to keep or remove all of it",
                shortcut: "C",
              },
            ]}
            onPick={(touch) => {
              set({ touch });
            }}
          />
          <Choice
            label={clicking ? "A click will" : "Brush"}
            value={options.keep ? "keep" : "erase"}
            disabled={!ready}
            options={[
              {
                id: "keep",
                label: "Keep",
                tip: clicking
                  ? "Click an object to bring it back. Hold Alt to erase it"
                  : "Paint parts back in. Hold Alt to erase",
                icon: Brush,
                shortcut: "X",
              },
              {
                id: "erase",
                label: "Erase",
                tip: clicking
                  ? "Click an object to take it away. Hold Alt to keep it"
                  : "Paint parts away. Hold Alt to keep",
                icon: Eraser,
                shortcut: "X",
              },
            ]}
            onPick={(b) => {
              set({ keep: b === "keep" });
            }}
          />
          {clicking ? (
            <LookStatus look={look}>
              <p className="text-2xs text-fg-subtle">
                Point at something in the photo to see what a click would{" "}
                {options.keep ? "keep" : "erase"}.
              </p>
            </LookStatus>
          ) : (
            <>
              <Slide
                label="Size"
                value={size}
                min={1}
                max={Math.max(1000, size)}
                unit=" px"
                onChange={(v) => {
                  set({ size: Math.round(v) });
                }}
              />
              <Slide
                label="Hardness"
                value={Math.round(options.hardness * 100)}
                min={0}
                max={100}
                unit="%"
                onChange={(v) => {
                  set({ hardness: v / 100 });
                }}
              />
            </>
          )}
          {cutout?.painted && (
            <Button
              size="sm"
              tooltip="Take off every keep and erase stroke, and every object clicked. The settings stay"
              onClick={() => {
                ipc.imageCommand(doc, "image.cutout.clear_paint", { id }).catch(fail);
              }}
            >
              Clear touch ups
            </Button>
          )}
        </Section>

        {values && (
          <>
            <Section title="Edge">
              <Slide
                label="Softness"
                value={Math.round(values.edge * 100)}
                min={-100}
                max={100}
                onChange={(v) => {
                  change({ edge: v / 100 });
                }}
              />
              <Slide
                label="Hair and fur"
                value={Math.round(values.hair * 100)}
                min={0}
                max={100}
                onChange={(v) => {
                  change({ hair: v / 100 });
                }}
              />
              <Slide
                label="Clean colours"
                value={Math.round(values.decontaminate * 100)}
                min={0}
                max={100}
                unit="%"
                onChange={(v) => {
                  change({ decontaminate: v / 100 });
                }}
              />
              <p className="text-2xs text-fg-subtle">
                Clean colours takes the old background&apos;s tint out of the edge.
              </p>
            </Section>

            <Section title="New background">
              <Choice
                label="New background"
                value={values.background.type}
                disabled={!ready}
                options={BACKGROUNDS}
                onPick={pickBackground}
              />
              {values.background.type === "color" && (
                <ColorField
                  label="Colour"
                  value={values.background.color}
                  onChange={(c) => {
                    change({ background: { type: "color", color: c } });
                  }}
                />
              )}
              {values.background.type === "blur" && (
                <Slide
                  label="Blur"
                  value={Math.round(values.background.amount * 100)}
                  min={0}
                  max={100}
                  onChange={(v) => {
                    change({ background: { type: "blur", amount: v / 100 } });
                  }}
                />
              )}
              {values.background.type === "picture" && (
                <p className="truncate text-xs text-fg-muted" title={values.background.path}>
                  {fileName(values.background.path)}
                </p>
              )}
            </Section>

            <Section title="Shadow">
              <Choice
                label="Shadow"
                value={values.shadow.type}
                disabled={!ready}
                options={SHADOWS}
                onPick={pickShadow}
              />
              {values.shadow.type === "keep" && (
                <Slide
                  label="Strength"
                  value={Math.round(values.shadow.strength * 100)}
                  min={0}
                  max={100}
                  unit="%"
                  onChange={(v) => {
                    change({ shadow: { type: "keep", strength: v / 100 } });
                  }}
                />
              )}
              {values.shadow.type === "drop" && (
                <DropShadowFields
                  shadow={values.shadow}
                  onChange={(shadow) => {
                    change({ shadow });
                  }}
                />
              )}
            </Section>
          </>
        )}
      </fieldset>

      <Section title="Finding the subject">
        <Choice
          label="Quality"
          value={options.quality}
          disabled={working}
          options={QUALITIES}
          onPick={(quality) => {
            set({ quality });
          }}
        />
        {cutout && (
          <Button
            size="sm"
            icon={<RefreshCw className="size-3.5" />}
            tooltip="Start over from what the model finds. Touch ups are cleared; undo brings them back"
            disabled={working}
            onClick={() => {
              find(options.quality);
            }}
          >
            Find the subject again
          </Button>
        )}
      </Section>
    </WarpPanel>
  );
}

type Drop = Extract<CutoutSettings["shadow"], { type: "drop" }>;

function DropShadowFields({
  shadow,
  onChange,
}: {
  shadow: Drop;
  onChange: (shadow: Drop) => void;
}) {
  return (
    <>
      <Slide
        label="Opacity"
        value={Math.round(shadow.opacity * 100)}
        min={0}
        max={100}
        unit="%"
        onChange={(v) => {
          onChange({ ...shadow, opacity: v / 100 });
        }}
      />
      <Slide
        label="Light from"
        value={shadow.angle}
        min={-180}
        max={180}
        unit="°"
        onChange={(v) => {
          onChange({ ...shadow, angle: v });
        }}
      />
      <Slide
        label="Distance"
        value={shadow.distance}
        min={0}
        max={Math.max(200, shadow.distance)}
        unit=" px"
        onChange={(v) => {
          onChange({ ...shadow, distance: v });
        }}
      />
      <Slide
        label="Softness"
        value={shadow.size}
        min={0}
        max={Math.max(200, shadow.size)}
        unit=" px"
        onChange={(v) => {
          onChange({ ...shadow, size: v });
        }}
      />
    </>
  );
}
