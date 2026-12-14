import { Aperture, X } from "lucide-react";
import { useEffect, useState } from "react";

import type { FilterPreview } from "../../../bindings/FilterPreview";
import type { LayerState } from "../../../bindings/LayerState";
import type { NodeCatalogue } from "../../../bindings/NodeCatalogue";
import { Button, IconButton } from "../../../components/Button";
import { ipc } from "../../../lib/ipc";
import { CameraRawSections } from "./CameraRawSections";
import { type CameraRawView, previewFor } from "./cameraRawPreview";
import type { Params } from "./controls";

const VIEWS: { id: CameraRawView; label: string; tip: string }[] = [
  { id: "after", label: "After", tip: "Show the picture with the changes" },
  { id: "before", label: "Before", tip: "Show the picture as it was when you opened Camera Raw" },
  { id: "split", label: "Split", tip: "Show before on the left and after on the right" },
];

/** the camera raw editor. it takes over the side panels while it is open, so the picture
 * stays on screen and shows every change live. nothing reaches the document until one of
 * the two apply buttons, and cancel leaves it exactly as it was. */
export function CameraRawDialog({
  doc,
  layer,
  catalogue,
  fail,
  onPreview,
  onClose,
}: {
  doc: string;
  layer: LayerState;
  catalogue: NodeCatalogue;
  fail: (err: unknown) => void;
  onPreview: (preview: FilterPreview | null) => void;
  onClose: () => void;
}) {
  const info = catalogue.nodes.find((n) => n.id === "effect.camera_raw");
  const [params, setParams] = useState<Params>({});
  const [view, setView] = useState<CameraRawView>("after");
  const [split, setSplit] = useState(0.5);

  useEffect(() => {
    onPreview(previewFor(layer.id, params, view, split));
  }, [layer.id, params, view, split, onPreview]);
  useEffect(
    () => () => {
      onPreview(null);
    },
    [onPreview],
  );

  const changed = Object.keys(params).length > 0;
  const finish = (work: Promise<unknown>) => {
    work
      .then(() => {
        onClose();
      })
      .catch(fail);
  };
  const asLayer = () => {
    finish(ipc.imageCommand(doc, "image.adjustment.add", { kind: "effect.camera_raw", params }));
  };
  const asSmartFilter = () => {
    const add = () =>
      ipc.imageCommand(doc, "image.smart.filter.add", {
        id: layer.id,
        entry: "camera_raw",
        params,
      });
    finish(
      layer.smart
        ? add()
        : ipc.imageCommand(doc, "image.smart.convert", { id: layer.id }).then(add),
    );
  };

  return (
    <div
      role="dialog"
      aria-label="Camera Raw"
      aria-modal="false"
      data-testid="camera-raw"
      className="flex h-full min-h-0 w-96 shrink-0 flex-col border-l border-line bg-panel"
      onKeyDown={(e) => {
        const typing = (e.target as HTMLElement).matches("input, select, textarea");
        if (e.key === "Escape") {
          onClose();
        } else if (!typing && e.key.toLowerCase() === "p") {
          setView((v) => (v === "before" ? "after" : "before"));
        }
      }}
    >
      <header className="flex items-center gap-2 border-b border-line px-3 py-2">
        <Aperture className="size-4 text-accent-text" />
        <div className="min-w-0 flex-1">
          <h2 className="text-sm font-semibold">Camera Raw</h2>
          <p className="truncate text-2xs text-fg-muted">on {layer.name}</p>
        </div>
        <IconButton
          size="sm"
          label="Close without changing the picture"
          icon={<X className="size-4" />}
          onClick={onClose}
        />
      </header>
      <div className="flex flex-col gap-1.5 border-b border-line px-3 py-2">
        <div role="radiogroup" aria-label="Before and after" className="flex gap-1">
          {VIEWS.map((v) => (
            <Button
              key={v.id}
              size="sm"
              tooltip={v.tip}
              role="radio"
              aria-checked={view === v.id}
              variant={view === v.id ? "primary" : "secondary"}
              className="flex-1"
              onClick={() => {
                setView(v.id);
              }}
            >
              {v.label}
            </Button>
          ))}
        </div>
        {view === "split" && (
          <label className="flex items-center gap-2 text-xs">
            Split at
            <input
              type="range"
              min={5}
              max={95}
              value={Math.round(split * 100)}
              aria-label="Where the split falls across the picture"
              onChange={(e) => {
                setSplit(Number(e.target.value) / 100);
              }}
              className="h-4 flex-1 accent-(--accent)"
            />
          </label>
        )}
        <p className="text-2xs text-fg-subtle">Press P to flip between before and after.</p>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-3 py-1">
        {info ? (
          <CameraRawSections
            info={info}
            params={params}
            wide
            onPatch={(patch) => {
              setParams((p) => ({ ...p, ...patch }));
            }}
          />
        ) : (
          <p className="py-4 text-sm text-fg-muted">Loading the controls…</p>
        )}
      </div>
      <footer className="flex flex-wrap items-center justify-end gap-1.5 border-t border-line bg-canvas/40 px-3 py-2.5">
        <Button
          size="sm"
          variant="ghost"
          tooltip="Put every slider back to zero"
          disabled={!changed}
          onClick={() => {
            setParams({});
          }}
        >
          Reset
        </Button>
        <span className="flex-1" />
        <Button size="sm" tooltip="Close without changing the picture" onClick={onClose}>
          Cancel
        </Button>
        <Button
          size="sm"
          tooltip="Keep the layer as a smart object and add Camera Raw as a filter you can edit later"
          disabled={!changed}
          onClick={asSmartFilter}
        >
          As smart filter
        </Button>
        <Button
          size="sm"
          variant="primary"
          tooltip="Add a Camera Raw adjustment layer above this layer"
          disabled={!changed}
          onClick={asLayer}
        >
          As adjustment layer
        </Button>
      </footer>
    </div>
  );
}
