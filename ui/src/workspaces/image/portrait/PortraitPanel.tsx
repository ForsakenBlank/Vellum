import { Aperture } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import type { FilterPreview } from "../../../bindings/FilterPreview";
import type { LayerState } from "../../../bindings/LayerState";
import type { NodeId } from "../../../bindings/NodeId";
import { Button } from "../../../components/Button";
import type { ViewportApi, ViewportTool } from "../../../components/viewport/tool";
import { ipc } from "../../../lib/ipc";
import { AiProgress } from "../AiProgress";
import { Slide } from "../style/StyleControls";
import { useAiJob } from "../useAiJob";
import { useLive } from "../warp/useLive";
import { WarpPanel } from "../warp/WarpPanel";
import { focusTool } from "./focusTool";
import { blurOf, DEPTH_BLUR, numberOf, pointOf } from "./portraitModel";

/**
 * fake portrait mode. it works out the depth of the layer and adds a smart filter as soon
 * as it opens, then lets the person click the focus and choose how much to blur. every
 * change is an ordinary step, so undo works and the filter can be edited again later.
 */
export function PortraitPanel({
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
  onPreview: (preview: FilterPreview | null) => void;
  onClose: () => void;
}) {
  const id = layer.id;
  const filter = blurOf(layer);
  const ready = filter !== undefined && layer.smart?.depth !== null;
  const { job, working, error, start, stop } = useAiJob(doc, "Portrait blur", fail);
  const [showDepth, setShowDepth] = useState(false);

  const find = useCallback(() => {
    start(() => ipc.imagePortraitBlur(doc, id));
  }, [start, doc, id]);

  // where the picture was when the panel opened, for cancel
  const opened = useRef<Promise<NodeId> | null>(null);
  const begun = useRef(false);
  useEffect(() => {
    if (begun.current) return;
    begun.current = true;
    opened.current = ipc.documentHistory(doc).then((h) => h.current);
    opened.current.catch(() => undefined);
    // also after the layer's contents changed and its depth went with them
    if (!ready && !working) find();
  }, [doc, ready, working, find]);

  const live = useLive({ filter: filter?.id ?? null, point: filter ? pointOf(filter) : null });
  useEffect(() => {
    live.set({ filter: filter?.id ?? null, point: filter ? pointOf(filter) : null });
    view?.redraw();
  }, [live, filter, view]);
  const tool = useMemo(
    () =>
      focusTool({
        doc,
        layer: id,
        filter: () => (ready ? live.get().filter : null),
        point: () => live.get().point,
        fail,
      }),
    [doc, id, ready, live, fail],
  );
  useEffect(() => {
    onTool(tool);
    return () => {
      onTool(null);
    };
  }, [tool, onTool]);

  // the depth map is only ever a preview, so it can never end up in a saved picture
  useEffect(() => {
    onPreview(
      showDepth && filter
        ? {
            layer: id,
            kind: DEPTH_BLUR,
            params: { ...filter.params, view: { type: "bool", value: true } },
            split: null,
            replace: filter.id,
          }
        : null,
    );
  }, [showDepth, filter, id, onPreview]);
  useEffect(
    () => () => {
      onPreview(null);
    },
    [onPreview],
  );

  const set = (key: string, value: number) => {
    if (!filter) return;
    ipc
      .imageCommand(doc, "image.smart.filter.set", {
        id,
        filter: filter.id,
        params: { [key]: { type: "float", value } },
      })
      .catch(fail);
  };
  const seal = () => {
    ipc.sealDocument(doc).catch(() => undefined);
  };

  const cancel = () => {
    const undo = async () => {
      if (job && working) await ipc.cancelJob(job.id).catch(() => undefined);
      const startNode = await opened.current;
      const { current } = await ipc.documentHistory(doc);
      if (startNode !== null && startNode !== current) await ipc.checkoutHistory(doc, startNode);
    };
    undo().catch(fail);
    onClose();
  };

  return (
    <WarpPanel
      title="Portrait blur"
      label="Portrait blur"
      icon={Aperture}
      subtitle={layer.name}
      testId="portrait-panel"
      busy={!ready}
      onOk={onClose}
      onCancel={cancel}
      okLabel="Done"
      okTooltip="Keep the blur. It stays editable as a smart filter"
      cancelTooltip="Take the blur off again. Esc"
    >
      {job && working && <AiProgress job={job} label="Working out the depth" onStop={stop} />}
      {!working && !ready && (
        <>
          {error && (
            <p role="alert" className="text-2xs text-danger">
              {error}
            </p>
          )}
          <Button size="sm" tooltip="Work out the depth of this layer again" onClick={find}>
            Try again
          </Button>
        </>
      )}
      {ready && (
        <div className="flex flex-col gap-3" onPointerUp={seal} onKeyUp={seal}>
          <p className="text-2xs text-fg-muted">
            Click the picture where it should be sharp. Everything as far away stays sharp.
          </p>
          <Slide
            label="Blur"
            value={numberOf(filter, "radius", 20)}
            min={0}
            max={200}
            unit=" px"
            onChange={(v) => {
              set("radius", v);
            }}
          />
          <Slide
            label="Sharp range"
            value={numberOf(filter, "range", 20)}
            min={0}
            max={100}
            unit="%"
            onChange={(v) => {
              set("range", v);
            }}
          />
          <Slide
            label="Focus"
            value={Math.round(numberOf(filter, "focus", 100))}
            min={0}
            max={100}
            unit="%"
            onChange={(v) => {
              set("focus", v);
            }}
          />
          <label className="flex items-center gap-2 text-xs">
            <input
              type="checkbox"
              checked={showDepth}
              onChange={(e) => {
                setShowDepth(e.target.checked);
              }}
              className="accent-(--accent)"
            />
            Show the depth map (white is near)
          </label>
        </div>
      )}
    </WarpPanel>
  );
}
