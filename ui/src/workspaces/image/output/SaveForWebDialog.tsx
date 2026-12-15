import { save } from "@tauri-apps/plugin-dialog";
import { Maximize, Minus, Plus } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import type { ImageState } from "../../../bindings/ImageState";
import type { IRect } from "../../../bindings/IRect";
import { Button, IconButton } from "../../../components/Button";
import { Dialog } from "../../../components/Dialog";
import { ipc } from "../../../lib/ipc";
import { useUi } from "../../../state/ui";
import { ExportFields } from "./exportFields";
import { EXT, rememberExport, useExportDraft } from "./exportSettings";
import { Row } from "./formControls";
import { WebPane } from "./WebPane";
import {
  type Pane,
  type WebCamera,
  type WebFrame,
  centreOf,
  fitCamera,
  formatBytes,
  formatMillis,
  pan,
  parseWebFrame,
  previewRegion,
  rectContains,
  scaledSize,
  visibleRect,
  webOptionsOf,
  zoomAt,
  zoomTo,
} from "./webModel";

const SCALES = [100, 75, 50, 25];
/** how long to wait after the last change before encoding, so a slider drag does not
 * start an encode for every step */
const SETTLE = 250;

/** save for web: the picture as it is next to the picture as the file will look, with the
 * real size of the encoded file and how long encoding took. both panes zoom and pan
 * together. the file saved is exactly what the right pane shows. */
export function SaveForWebDialog({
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
  const [scale, setScale] = useState(100);
  const [frame, setFrame] = useState<WebFrame | null>(null);
  // which request the frame on screen answers, so "busy" is known without an effect
  const [answered, setAnswered] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const [pane, setPane] = useState<Pane>({ w: 0, h: 0 });
  const [camera, setCamera] = useState<WebCamera | null>(null);
  // where the camera looks once the preview was last asked for, for pictures too big to
  // send whole
  const [wanted, setWanted] = useState<IRect | null>(null);

  const size = useMemo(
    () => scaledSize(state.width, state.height, scale),
    [state.width, state.height, scale],
  );
  const options = useMemo(() => webOptionsOf(draft, scale), [draft, scale]);
  const cam = camera ?? fitCamera(size, pane);

  const onPane = useCallback((p: Pane) => {
    setPane((old) => (old.w === p.w && old.h === p.h ? old : p));
  }, []);
  const onPan = useCallback(
    (dx: number, dy: number) => {
      setCamera((c) => pan(c ?? fitCamera(size, pane), dx, dy, size, pane));
    },
    [size, pane],
  );
  const onZoom = useCallback(
    (factor: number, at: [number, number]) => {
      setCamera((c) => zoomAt(c ?? fitCamera(size, pane), factor, at, size, pane));
    },
    [size, pane],
  );

  // a new scale is a new picture: look at all of it again
  const [seenScale, setSeenScale] = useState(scale);
  if (seenScale !== scale) {
    setSeenScale(scale);
    setCamera(null);
    setWanted(null);
  }

  // a big picture is sent in part: ask again when the view leaves what was sent
  const seen = visibleRect(cam, size, pane);
  const loaded = frame?.meta.view;
  const whole = size.w * size.h <= previewRegion(size, [0, 0]).w * previewRegion(size, [0, 0]).h;
  const needMore = !whole && pane.w > 0 && loaded !== undefined && !rectContains(loaded, seen);
  const centre = centreOf(cam, pane);
  useEffect(() => {
    if (!needMore) return;
    const timer = window.setTimeout(() => {
      setWanted(previewRegion(size, centre));
    }, SETTLE);
    return () => {
      window.clearTimeout(timer);
    };
    // the centre is a fresh array each render; its numbers are what matter
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [needMore, size, centre[0], centre[1]]);

  const region = useMemo(
    () => wanted ?? previewRegion(size, [size.w / 2, size.h / 2]),
    [wanted, size],
  );
  const key = JSON.stringify([doc, options, region]);
  const busy = answered !== key;
  const asked = useRef(0);
  useEffect(() => {
    if (!open) return;
    const ticket = ++asked.current;
    const timer = window.setTimeout(() => {
      ipc
        .imageWebFrame(doc, options, region)
        .then((buffer) => {
          if (ticket !== asked.current) return;
          setFrame(parseWebFrame(buffer));
          setProblem(null);
          setAnswered(key);
        })
        .catch((err: unknown) => {
          if (ticket !== asked.current) return;
          setProblem(String(err));
          setAnswered(key);
        });
    }, SETTLE);
    return () => {
      window.clearTimeout(timer);
    };
  }, [open, doc, options, region, key]);

  if (!open) return null;

  const meta = frame?.meta;
  const ext = EXT[draft.options.format];
  const kind = draft.options.format.toUpperCase();
  const optimisedCaption = meta
    ? `${kind} · ${formatBytes(meta.bytes)} · encoded in ${formatMillis(meta.millis)}`
    : busy
      ? "Encoding…"
      : "";
  const go = async () => {
    const final = {
      ...draft.options,
      target: draft.fit ? { amount: draft.amount, unit: draft.unit } : null,
    };
    rememberExport(final);
    const stem = title.replace(/\.[^.]+$/, "") || "Untitled";
    const path = await save({
      title: `Save ${title} for the web`,
      defaultPath: `${stem}.${ext}`,
      filters: [{ name: ext.toUpperCase(), extensions: [ext] }],
    });
    if (!path) return;
    onClose();
    await ipc.imageSaveWeb(doc, path, options);
    useUi.getState().toast({
      level: "info",
      title: "Saving for the web",
      body: "The file is being saved with the settings you previewed. The jobs panel shows when it is done.",
    });
  };
  const zoomPercent = Math.round(cam.zoom * 100);
  return (
    <Dialog
      open
      onOpenChange={(o) => {
        if (!o) onClose();
      }}
      title="Save for web"
      width="76rem"
      footer={
        <>
          <Button tooltip="Close without saving" variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button
            tooltip="Pick where to save the optimised file"
            variant="primary"
            disabled={frame === null}
            onClick={() => {
              go().catch(fail);
            }}
          >
            Save…
          </Button>
        </>
      }
    >
      <div className="flex h-[min(34rem,70vh)] gap-4 px-5 py-4" data-testid="save-for-web">
        <div className="flex min-w-0 flex-1 flex-col gap-2">
          <div className="flex min-h-0 flex-1 gap-3">
            <WebPane
              testId="web-original"
              label="Original"
              caption={`${String(size.w)} × ${String(size.h)} px`}
              pixels={frame?.original ?? null}
              region={meta?.view ?? null}
              camera={cam}
              busy={busy}
              onPane={onPane}
              onPan={onPan}
              onZoom={onZoom}
            />
            <WebPane
              testId="web-optimised"
              label="Optimised"
              caption={optimisedCaption}
              pixels={frame?.optimized ?? null}
              region={meta?.view ?? null}
              camera={cam}
              busy={busy}
              onPane={onPane}
              onPan={onPan}
              onZoom={onZoom}
            />
          </div>
          <div className="flex items-center gap-1">
            <IconButton
              size="sm"
              label="Zoom out"
              icon={<Minus className="size-3.5" />}
              onClick={() => {
                onZoom(1 / 1.5, [pane.w / 2, pane.h / 2]);
              }}
            />
            <span className="w-12 text-center text-xs tabular-nums" aria-label="Zoom">
              {`${String(zoomPercent)}%`}
            </span>
            <IconButton
              size="sm"
              label="Zoom in"
              icon={<Plus className="size-3.5" />}
              onClick={() => {
                onZoom(1.5, [pane.w / 2, pane.h / 2]);
              }}
            />
            <IconButton
              size="sm"
              label="Fit the picture in the panes"
              icon={<Maximize className="size-3.5" />}
              onClick={() => {
                setCamera(null);
              }}
            />
            <Button
              size="sm"
              variant="ghost"
              tooltip="Show the picture at its real size"
              onClick={() => {
                setCamera(zoomTo(cam, 1, size, pane));
              }}
            >
              100%
            </Button>
            {meta && (
              <p className="min-w-0 flex-1 truncate text-right text-2xs text-fg-muted">
                {`Size before fitting: ${String(meta.width)} × ${String(meta.height)} px`}
                {!whole ? ". This picture is big, so only the part in view is previewed." : ""}
              </p>
            )}
          </div>
          {problem && (
            <p role="alert" className="text-xs text-danger">
              {problem}
            </p>
          )}
        </div>
        <div className="flex w-72 shrink-0 flex-col gap-3 overflow-y-auto pr-1">
          <ExportFields
            draft={draft}
            onChange={setDraft}
            depth={state.depth}
            profile={state.profile}
          />
          <Row label="Size">
            <select
              aria-label="Size of the saved picture"
              value={SCALES.includes(scale) ? scale : "custom"}
              onChange={(e) => {
                if (e.target.value !== "custom") setScale(Number(e.target.value));
              }}
              className="h-(--row) rounded-md border border-line bg-raised px-2"
            >
              {SCALES.map((s) => (
                <option key={s} value={s}>
                  {`${String(s)}%`}
                </option>
              ))}
              {!SCALES.includes(scale) && <option value="custom">{`${String(scale)}%`}</option>}
            </select>
          </Row>
          {meta && (
            <dl className="flex flex-col gap-1 rounded-md border border-line bg-raised px-3 py-2 text-xs">
              <div className="flex justify-between gap-2">
                <dt className="text-fg-muted">File size</dt>
                <dd className="font-medium tabular-nums" data-testid="web-size">
                  {formatBytes(meta.bytes)}
                </dd>
              </div>
              <div className="flex justify-between gap-2">
                <dt className="text-fg-muted">Encoding took</dt>
                <dd className="tabular-nums" data-testid="web-time">
                  {formatMillis(meta.millis)}
                </dd>
              </div>
              {meta.changes.map((c) => (
                <p key={c} className="pt-0.5 text-2xs text-fg-subtle">
                  {c}
                </p>
              ))}
            </dl>
          )}
        </div>
      </div>
    </Dialog>
  );
}
