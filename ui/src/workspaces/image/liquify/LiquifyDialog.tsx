import {
  Flame,
  Hand,
  Maximize2,
  Minimize2,
  RotateCw,
  Snowflake,
  Undo2,
  Waves,
  Waypoints,
  type LucideIcon,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";

import type { ImageState } from "../../../bindings/ImageState";
import type { LayerState } from "../../../bindings/LayerState";
import type { LiquifyBrush } from "../../../bindings/LiquifyBrush";
import type { LiquifyTool } from "../../../bindings/LiquifyTool";
import { Button } from "../../../components/Button";
import { Tooltip } from "../../../components/Tooltip";
import type { ViewportApi, ViewportTool } from "../../../components/viewport/tool";
import { ipc } from "../../../lib/ipc";
import { Check, Num } from "../optionControls";
import { type Pt } from "../toolKit";
import { WarpPanel } from "../warp/WarpPanel";
import { warpArea } from "../warp/meshMath";
import { useLive } from "../warp/useLive";
import { useWarpSession } from "../warp/warpSession";
import { FaceControls } from "./FaceControls";
import { FreezeMask } from "./freezeMask";
import type { FaceBox } from "./faceModel";
import {
  LIQUIFY_TOOLS,
  type LiquifyOptions,
  THAW_ALL,
  defaultLiquify,
  stepSize,
  toolForKey,
} from "./liquifyModel";
import { liquifyTool } from "./liquifyTool";
import { useFaces } from "./useFaces";

const ICONS: Record<LiquifyTool, LucideIcon> = {
  forwardWarp: Hand,
  twirl: RotateCw,
  pucker: Minimize2,
  bloat: Maximize2,
  smooth: Waves,
  reconstruct: Undo2,
  freeze: Snowflake,
  thaw: Flame,
};

/**
 * the liquify dialog. the brush moves a mesh in the engine and the picture redraws on the
 * gpu, so the canvas shows the warp as it is painted. ok commits it as one step.
 */
export function LiquifyDialog({
  doc,
  layer,
  state,
  view,
  fail,
  onTool,
  onClose,
}: {
  doc: string;
  layer: LayerState;
  state: ImageState;
  view: ViewportApi | null;
  fail: (err: unknown) => void;
  onTool: (tool: ViewportTool | null) => void;
  onClose: () => void;
}) {
  const session = useWarpSession(doc, layer.id, fail);
  const [options, setOptions] = useState<LiquifyOptions>(defaultLiquify);
  const [showMask, setShowMask] = useState(true);
  // what the brush reads on every pointer move
  const live = useLive({ options: defaultLiquify, showMask: true });
  useEffect(() => {
    live.set({ options, showMask });
    view?.redraw();
  }, [live, options, showMask, view]);

  const area = useMemo(
    () => warpArea(layer.bounds, { width: state.width, height: state.height }),
    [layer.bounds, state.width, state.height],
  );
  const mask = useMemo(() => new FreezeMask(area), [area]);
  const { enqueue } = session;
  const faces = useFaces(doc, enqueue, fail);
  // the face the sliders are for is boxed on the picture when there are several
  const boxed =
    faces.phase.kind === "found" && faces.phase.boxes.length > 1
      ? faces.phase.boxes[faces.chosen]
      : undefined;
  const box = useLive<{ rect: FaceBox | null }>({ rect: null });
  useEffect(() => {
    box.set({ rect: boxed ?? null });
    view?.redraw();
  }, [box, boxed, view]);

  const pick = useCallback((tool: LiquifyTool) => {
    setOptions((o) => ({ ...o, tool }));
  }, []);
  const tool = useMemo(
    () =>
      liquifyTool({
        options: () => live.get().options,
        send: (brush: LiquifyBrush, points: Pt[]) =>
          enqueue(() => ipc.imageLiquify(doc, brush, points)).catch(fail),
        mask,
        showMask: () => live.get().showMask,
        boxed: () => box.get().rect,
        pick,
      }),
    [doc, enqueue, fail, mask, pick, live, box],
  );
  useEffect(() => {
    onTool(tool);
    return () => {
      onTool(null);
    };
  }, [tool, onTool]);

  const set = (patch: Partial<LiquifyOptions>) => {
    setOptions((o) => ({ ...o, ...patch }));
  };
  const restoreAll = () => {
    mask.clear();
    faces.rest();
    void session
      .end(false, "")
      .then(() => session.begin())
      .then(() => view?.redraw());
  };
  const thawAll = () => {
    mask.clear();
    void enqueue(() => ipc.imageLiquify(doc, THAW_ALL, [[0, 0]]))
      .catch(fail)
      .then(() => view?.redraw());
  };
  const ok = () => {
    session
      .end(true, "Liquify")
      .then(onClose)
      .catch((err: unknown) => {
        fail(err);
      });
  };
  const cancel = () => {
    void session
      .end(false, "")
      .catch(() => undefined)
      .then(onClose);
  };

  return (
    <WarpPanel
      title="Liquify"
      label="Liquify"
      icon={Waypoints}
      subtitle={`on ${layer.name}`}
      testId="liquify"
      busy={!session.ready}
      onOk={ok}
      onCancel={cancel}
      onKeyDown={(e) => {
        if ((e.target as HTMLElement).matches("input, select, textarea")) return;
        const picked = toolForKey(e.key);
        if (picked && !e.ctrlKey && !e.metaKey) {
          pick(picked);
        } else if (e.key === "[" || e.key === "]") {
          set({ size: stepSize(options.size, e.key === "]" ? 1 : -1) });
        }
      }}
    >
      <div role="radiogroup" aria-label="Liquify tool" className="grid grid-cols-4 gap-1">
        {LIQUIFY_TOOLS.map((t) => {
          const Icon = ICONS[t.id];
          return (
            <Tooltip key={t.id} text={t.tip} shortcut={t.key}>
              <button
                type="button"
                role="radio"
                aria-checked={options.tool === t.id}
                aria-label={t.label}
                onClick={() => {
                  pick(t.id);
                }}
                className={`flex h-12 flex-col items-center justify-center gap-0.5 rounded-md border text-2xs ${options.tool === t.id ? "border-accent bg-accent-soft text-accent-text" : "border-line bg-raised text-fg-muted hover:text-fg"}`}
              >
                <Icon className="size-4" />
                {t.label.split(" ")[0]}
              </button>
            </Tooltip>
          );
        })}
      </div>
      <div className="flex flex-col gap-1.5">
        <Num
          label="Size"
          tip="Brush size. [ and ] change it"
          value={options.size}
          min={1}
          max={2000}
          unit="px"
          onChange={(v) => {
            set({ size: v });
          }}
        />
        <Num
          label="Density"
          tip="How soft the brush edge is. Low is a hard edge, high fades out to nothing"
          value={Math.round(options.density * 100)}
          min={0}
          max={100}
          onChange={(v) => {
            set({ density: v / 100 });
          }}
        />
        <Num
          label="Pressure"
          tip="How much each step of the brush moves"
          value={Math.round(options.pressure * 100)}
          min={1}
          max={100}
          onChange={(v) => {
            set({ pressure: v / 100 });
          }}
        />
        <Num
          label="Rate"
          tip="How quickly a held brush keeps working, for twirl, pucker, bloat, smooth and reconstruct"
          value={Math.round(options.rate * 100)}
          min={0}
          max={100}
          onChange={(v) => {
            set({ rate: v / 100 });
          }}
        />
        <Check
          label="Use pen pressure"
          tip="A pen's pressure scales the brush pressure"
          checked={options.penPressure}
          onChange={(v) => {
            set({ penPressure: v });
          }}
        />
        <Check
          label="Show freeze mask"
          tip="Tint what the freeze brush has painted"
          checked={showMask}
          onChange={setShowMask}
        />
      </div>
      <div className="flex gap-2">
        <Button
          size="sm"
          className="flex-1"
          tooltip="Put the picture back as it was and clear the freeze mask"
          onClick={restoreAll}
        >
          Restore all
        </Button>
        <Button
          size="sm"
          className="flex-1"
          tooltip="Rub out the whole freeze mask"
          onClick={thawAll}
        >
          Thaw all
        </Button>
      </div>
      <p className="text-2xs text-fg-subtle">
        Drag on the picture to push it around. Paint the freeze mask over what should stay put. Alt
        does nothing here; Esc leaves the picture as it was.
      </p>
      <FaceControls faces={faces} ready={session.ready} />
    </WarpPanel>
  );
}
