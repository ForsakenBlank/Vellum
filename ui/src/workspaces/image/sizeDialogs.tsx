import { save } from "@tauri-apps/plugin-dialog";
import { Link2, Link2Off } from "lucide-react";
import { useState } from "react";

import type { ImageState } from "../../bindings/ImageState";
import type { Interpolation } from "../../bindings/Interpolation";
import { Button, IconButton } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { Tooltip } from "../../components/Tooltip";
import { ipc } from "../../lib/ipc";
import { useUi } from "../../state/ui";
import { type ViewAids, useAids } from "./session";
import { keepRatio } from "./geometry";
import { useImageTools } from "./store";
import { Num, Row } from "./output/formControls";
import { ExportFields } from "./output/exportFields";
import { EXT, finalOptions, rememberExport, useExportDraft } from "./output/exportSettings";

// canvas size, image size, export and grid settings

/** where the picture stays when the canvas grows or shrinks, as fractions */
const ANCHORS: [number, number][] = [
  [0, 0],
  [0.5, 0],
  [1, 0],
  [0, 0.5],
  [0.5, 0.5],
  [1, 0.5],
  [0, 1],
  [0.5, 1],
  [1, 1],
];

const ANCHOR_NAMES = [
  "Top left",
  "Top",
  "Top right",
  "Left",
  "Middle",
  "Right",
  "Bottom left",
  "Bottom",
  "Bottom right",
];

type Extend = "transparent" | "white" | "black" | "background" | "foreground";

export function CanvasSizeDialog({
  doc,
  state,
  open,
  onClose,
  fail,
}: {
  doc: string;
  state: ImageState;
  open: boolean;
  onClose: () => void;
  fail: (err: unknown) => void;
}) {
  const tools = useImageTools();
  const [width, setWidth] = useState(state.width);
  const [height, setHeight] = useState(state.height);
  const [relative, setRelative] = useState(false);
  const [anchor, setAnchor] = useState(4);
  const [extend, setExtend] = useState<Extend>("transparent");
  if (!open) return null;
  const w = relative ? state.width + width : width;
  const h = relative ? state.height + height : height;
  const apply = () => {
    onClose();
    const c =
      extend === "white"
        ? [1, 1, 1]
        : extend === "black"
          ? [0, 0, 0]
          : extend === "background"
            ? tools.background
            : extend === "foreground"
              ? tools.foreground
              : null;
    ipc
      .imageCommand(doc, "image.canvas.size", {
        width: Math.round(w),
        height: Math.round(h),
        anchor: ANCHORS[anchor] ?? [0.5, 0.5],
        fill: c ? [c[0], c[1], c[2], 1] : null,
      })
      .catch(fail);
  };
  return (
    <Dialog
      open
      onOpenChange={(o) => {
        if (!o) onClose();
      }}
      title="Canvas size"
      description="Adds or takes away canvas around the picture without scaling it. Pixels outside the canvas are kept and come back if it grows again."
      width="28rem"
      footer={
        <>
          <Button tooltip="Close without changing the canvas" variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button tooltip="Change the canvas size" variant="primary" onClick={apply}>
            Apply
          </Button>
        </>
      }
    >
      <form
        className="flex flex-col gap-3 px-5 py-4"
        onSubmit={(e) => {
          e.preventDefault();
          apply();
        }}
      >
        <p className="text-xs text-fg-subtle">
          {`Now ${String(state.width)} × ${String(state.height)} px, after ${String(Math.round(w))} × ${String(Math.round(h))} px`}
        </p>
        <Row label="Width">
          <Num
            label="Width"
            value={width}
            min={relative ? -state.width + 1 : 1}
            onChange={setWidth}
          />
          <span className="w-6 text-xs text-fg-subtle">px</span>
        </Row>
        <Row label="Height">
          <Num
            label="Height"
            value={height}
            min={relative ? -state.height + 1 : 1}
            onChange={setHeight}
          />
          <span className="w-6 text-xs text-fg-subtle">px</span>
        </Row>
        <label className="flex items-center gap-2 text-sm">
          <input
            type="checkbox"
            checked={relative}
            onChange={(e) => {
              setRelative(e.target.checked);
              setWidth(e.target.checked ? 0 : state.width);
              setHeight(e.target.checked ? 0 : state.height);
            }}
            className="accent-(--accent)"
          />
          Relative: add or take away this much
        </label>
        <div className="flex items-start justify-between gap-3 text-sm">
          Anchor
          <div role="radiogroup" aria-label="Anchor" className="grid grid-cols-3 gap-1">
            {ANCHORS.map((_, i) => (
              <Tooltip
                key={ANCHOR_NAMES[i]}
                text={`Keep the picture at the ${(ANCHOR_NAMES[i] ?? "").toLowerCase()}`}
              >
                <button
                  type="button"
                  role="radio"
                  aria-checked={anchor === i}
                  aria-label={ANCHOR_NAMES[i]}
                  onClick={() => {
                    setAnchor(i);
                  }}
                  className={`size-7 rounded-md border ${anchor === i ? "border-accent bg-accent-soft" : "border-line hover:bg-elevated"}`}
                />
              </Tooltip>
            ))}
          </div>
        </div>
        <Row label="New canvas">
          <select
            value={extend}
            onChange={(e) => {
              setExtend(e.target.value as Extend);
            }}
            className="h-(--row) w-48 rounded-md border border-line bg-raised px-2"
          >
            <option value="transparent">See through</option>
            <option value="white">White</option>
            <option value="black">Black</option>
            <option value="background">Background colour</option>
            <option value="foreground">Foreground colour</option>
          </select>
        </Row>
      </form>
    </Dialog>
  );
}

const RESAMPLE: [Interpolation, string][] = [
  ["bicubic", "Bicubic, smooth and sharp"],
  ["bilinear", "Bilinear, softer"],
  ["nearest", "Nearest neighbour, hard edges"],
];

export function ImageSizeDialog({
  doc,
  state,
  open,
  onClose,
  fail,
}: {
  doc: string;
  state: ImageState;
  open: boolean;
  onClose: () => void;
  fail: (err: unknown) => void;
}) {
  const [width, setWidth] = useState(state.width);
  const [height, setHeight] = useState(state.height);
  const [unit, setUnit] = useState<"px" | "%">("px");
  const [linked, setLinked] = useState(true);
  const [resample, setResample] = useState<Interpolation>("bicubic");
  const [resolution, setResolution] = useState(state.resolution);
  if (!open) return null;
  const toPx = (v: number, base: number) => (unit === "%" ? Math.round((v / 100) * base) : v);
  const shown = (px: number, base: number) => (unit === "%" ? (px / base) * 100 : px);
  const apply = () => {
    onClose();
    ipc
      .imageCommand(doc, "image.image.size", {
        width: Math.max(1, Math.round(width)),
        height: Math.max(1, Math.round(height)),
        interpolation: resample,
        resolution: resolution !== state.resolution ? resolution : null,
      })
      .catch(fail);
  };
  const megapixels = (width * height) / 1e6;
  return (
    <Dialog
      open
      onOpenChange={(o) => {
        if (!o) onClose();
      }}
      title="Image size"
      description="Scales the whole picture, every layer and mask with it."
      width="28rem"
      footer={
        <>
          <Button tooltip="Close without scaling" variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button tooltip="Scale the picture" variant="primary" onClick={apply}>
            Apply
          </Button>
        </>
      }
    >
      <form
        className="flex flex-col gap-3 px-5 py-4"
        onSubmit={(e) => {
          e.preventDefault();
          apply();
        }}
      >
        <p className="text-xs text-fg-subtle">
          {`Now ${String(state.width)} × ${String(state.height)} px, after ${String(Math.round(width))} × ${String(Math.round(height))} px (${megapixels.toFixed(1)} megapixels)`}
        </p>
        <div className="flex items-center gap-2">
          <div className="flex flex-1 flex-col gap-3">
            <Row label="Width">
              <Num
                label="Width"
                value={shown(width, state.width)}
                min={unit === "%" ? 0.01 : 1}
                onChange={(v) => {
                  const px = Math.max(1, toPx(v, state.width));
                  setWidth(px);
                  if (linked) setHeight(keepRatio(px, state.width, state.height));
                }}
              />
            </Row>
            <Row label="Height">
              <Num
                label="Height"
                value={shown(height, state.height)}
                min={unit === "%" ? 0.01 : 1}
                onChange={(v) => {
                  const px = Math.max(1, toPx(v, state.height));
                  setHeight(px);
                  if (linked) setWidth(keepRatio(px, state.height, state.width));
                }}
              />
            </Row>
          </div>
          <IconButton
            label={linked ? "Keep proportions (on)" : "Keep proportions (off)"}
            active={linked}
            icon={linked ? <Link2 className="size-4" /> : <Link2Off className="size-4" />}
            onClick={() => {
              setLinked((l) => !l);
            }}
          />
          <select
            aria-label="Unit"
            value={unit}
            onChange={(e) => {
              setUnit(e.target.value as "px" | "%");
            }}
            className="h-(--row) rounded-md border border-line bg-raised px-1"
          >
            <option value="px">px</option>
            <option value="%">%</option>
          </select>
        </div>
        <Row label="Resolution">
          <Num label="Resolution" value={resolution} onChange={setResolution} />
          <span className="w-6 text-xs text-fg-subtle">ppi</span>
        </Row>
        <Row label="Resample">
          <select
            value={resample}
            onChange={(e) => {
              setResample(e.target.value as Interpolation);
            }}
            className="h-(--row) w-56 rounded-md border border-line bg-raised px-2"
          >
            {RESAMPLE.map(([id, text]) => (
              <option key={id} value={id}>
                {text}
              </option>
            ))}
          </select>
        </Row>
      </form>
    </Dialog>
  );
}

export function ExportDialog({
  doc,
  title,
  state,
  open,
  onClose,
  fail,
}: {
  doc: string;
  title: string;
  state: ImageState;
  open: boolean;
  onClose: () => void;
  fail: (err: unknown) => void;
}) {
  const [draft, setDraft] = useExportDraft();
  if (!open) return null;
  const go = async () => {
    const final = finalOptions(draft);
    rememberExport(final);
    const ext = EXT[final.format];
    const stem = title.replace(/\.[^.]+$/, "") || "Untitled";
    const path = await save({
      title: `Export ${title}`,
      defaultPath: `${stem}.${ext}`,
      filters: [{ name: ext.toUpperCase(), extensions: [ext] }],
    });
    if (!path) return;
    onClose();
    await ipc.imageExport(doc, path, final);
    useUi.getState().toast({
      level: "info",
      title: "Exporting",
      body: "The picture is being saved. It shows in the jobs panel when it is done.",
    });
  };
  return (
    <Dialog
      open
      onOpenChange={(o) => {
        if (!o) onClose();
      }}
      title="Export as"
      width="30rem"
      footer={
        <>
          <Button tooltip="Close without exporting" variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button
            tooltip="Pick where to save it"
            variant="primary"
            onClick={() => {
              go().catch(fail);
            }}
          >
            Export
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3 px-5 py-4">
        <ExportFields
          draft={draft}
          onChange={setDraft}
          depth={state.depth}
          profile={state.profile}
        />
      </div>
    </Dialog>
  );
}

export function GridDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const aids = useAids();
  if (!open) return null;
  const check = (key: keyof ViewAids, label: string) => (
    <label className="flex items-center gap-2 text-sm">
      <input
        type="checkbox"
        checked={Boolean(aids[key])}
        onChange={(e) => {
          aids.set({ [key]: e.target.checked });
        }}
        className="accent-(--accent)"
      />
      {label}
    </label>
  );
  return (
    <Dialog
      open
      onOpenChange={(o) => {
        if (!o) onClose();
      }}
      title="Grid, guides and snapping"
      width="24rem"
      footer={
        <Button tooltip="Close" variant="primary" onClick={onClose}>
          Done
        </Button>
      }
    >
      <div className="flex flex-col gap-3 px-5 py-4">
        <Row label="Grid line every">
          <Num
            label="Grid spacing"
            value={aids.gridSize}
            onChange={(v) => {
              aids.set({ gridSize: Math.max(1, v) });
            }}
          />
          <span className="w-6 text-xs text-fg-subtle">px</span>
        </Row>
        <Row label="Subdivisions">
          <Num
            label="Subdivisions"
            value={aids.gridDivisions}
            max={64}
            onChange={(v) => {
              aids.set({ gridDivisions: Math.max(1, Math.round(v)) });
            }}
          />
        </Row>
        <h4 className="pt-1 text-xs font-medium text-fg-muted">Snap to</h4>
        {check("snapGuides", "Guides")}
        {check("snapGrid", "The grid, while it shows")}
        {check("snapCanvas", "Canvas edges and middle")}
        {check("snapLayers", "Other layers (smart guides)")}
        <p className="text-2xs text-fg-subtle">
          Hold Ctrl while dragging to place something without snapping.
        </p>
      </div>
    </Dialog>
  );
}
