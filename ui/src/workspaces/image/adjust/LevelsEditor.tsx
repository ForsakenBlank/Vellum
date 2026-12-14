import { RotateCcw, Wand2 } from "lucide-react";
import { useRef } from "react";

import { Button, IconButton } from "../../../components/Button";
import { histogramPath } from "./curveMath";
import {
  type Levels,
  autoLevels,
  defaultLevels,
  midtoneLevel,
  roundGamma,
  setInputBlack,
  setInputWhite,
  setMidtoneAt,
  setOutputBlack,
  setOutputWhite,
} from "./levelsMath";
import { NumberField } from "./NumberField";

const W = 256;
const H = 72;

/** a draggable triangle under a strip. `value` is 0 to 255 along the strip. */
function Handle({
  label,
  value,
  fill,
  strip,
  onMove,
}: {
  label: string;
  value: number;
  fill: string;
  strip: React.RefObject<HTMLDivElement | null>;
  onMove: (level: number) => void;
}) {
  const levelOf = (clientX: number) => {
    const r = strip.current?.getBoundingClientRect();
    if (!r || r.width === 0) return value;
    return ((clientX - r.left) / r.width) * 255;
  };
  return (
    <button
      type="button"
      role="slider"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={255}
      aria-valuenow={Math.round(value)}
      onPointerDown={(e) => {
        e.currentTarget.setPointerCapture(e.pointerId);
        onMove(levelOf(e.clientX));
      }}
      onPointerMove={(e) => {
        if (e.buttons & 1) onMove(levelOf(e.clientX));
      }}
      onKeyDown={(e) => {
        const step = e.shiftKey ? 10 : 1;
        if (e.key === "ArrowLeft" || e.key === "ArrowDown") {
          e.preventDefault();
          onMove(value - step);
        } else if (e.key === "ArrowRight" || e.key === "ArrowUp") {
          e.preventDefault();
          onMove(value + step);
        }
      }}
      className="absolute top-0 h-3 w-3 -translate-x-1/2 cursor-ew-resize touch-none border-0 p-0 outline-none focus-visible:drop-shadow-[0_0_2px_var(--accent)]"
      style={{
        left: `${String((value / 255) * 100)}%`,
        background: fill,
        clipPath: "polygon(50% 0, 100% 100%, 0 100%)",
      }}
    />
  );
}

/** the levels editor: the histogram with black, midtone and white sliders under it, the
 * output range below, and the numbers for each */
export function LevelsEditor({
  levels,
  histogram,
  channelLabel,
  color,
  onChange,
}: {
  levels: Levels;
  histogram: number[] | undefined;
  channelLabel: string;
  color: string;
  onChange: (next: Levels) => void;
}) {
  const inputStrip = useRef<HTMLDivElement>(null);
  const outputStrip = useRef<HTMLDivElement>(null);
  const changed = JSON.stringify(levels) !== JSON.stringify(defaultLevels);
  return (
    <div className="flex flex-col gap-1.5" data-testid="levels-editor">
      <div className="flex items-center gap-1.5">
        <span className="flex-1 text-xs font-medium text-fg-muted">Input levels</span>
        <Button
          size="sm"
          variant="ghost"
          tooltip="Set the black and white points from the picture, clipping a tiny share at each end"
          icon={<Wand2 className="size-3.5" />}
          disabled={!histogram}
          onClick={() => {
            if (histogram) onChange(autoLevels(histogram));
          }}
        >
          Auto
        </Button>
        <IconButton
          size="sm"
          label="Reset levels"
          disabled={!changed}
          icon={<RotateCcw className="size-3.5" />}
          onClick={() => {
            onChange(defaultLevels);
          }}
        />
      </div>
      <svg
        viewBox={`0 0 ${String(W)} ${String(H)}`}
        role="img"
        aria-label={`${channelLabel} histogram`}
        className="w-full rounded-md border border-line bg-canvas"
        preserveAspectRatio="none"
        style={{ height: H }}
      >
        {histogram && <path d={histogramPath(histogram, W, H)} fill={color} opacity={0.7} />}
      </svg>
      <div ref={inputStrip} className="relative -mt-1 h-3">
        <Handle
          label="Black point"
          value={levels.inputBlack}
          fill="#111"
          strip={inputStrip}
          onMove={(v) => {
            onChange(setInputBlack(levels, v));
          }}
        />
        <Handle
          label="Midtones"
          value={midtoneLevel(levels)}
          fill="#888"
          strip={inputStrip}
          onMove={(v) => {
            onChange(setMidtoneAt(levels, v));
          }}
        />
        <Handle
          label="White point"
          value={levels.inputWhite}
          fill="#eee"
          strip={inputStrip}
          onMove={(v) => {
            onChange(setInputWhite(levels, v));
          }}
        />
      </div>
      <div className="flex items-center gap-1.5">
        <NumberField
          label="Input black"
          value={levels.inputBlack}
          min={0}
          max={254}
          className="w-14"
          onChange={(v) => {
            onChange(setInputBlack(levels, v));
          }}
        />
        <NumberField
          label="Gamma"
          value={levels.gamma}
          step={0.05}
          shown={levels.gamma.toFixed(2)}
          className="w-14"
          onChange={(v) => {
            onChange({ ...levels, gamma: roundGamma(v) });
          }}
        />
        <NumberField
          label="Input white"
          value={levels.inputWhite}
          min={1}
          max={255}
          className="w-14"
          onChange={(v) => {
            onChange(setInputWhite(levels, v));
          }}
        />
      </div>
      <span className="mt-1 text-xs font-medium text-fg-muted">Output levels</span>
      <div
        className="h-3 rounded-sm border border-line"
        style={{ background: "linear-gradient(to right, #000, #fff)" }}
      />
      <div ref={outputStrip} className="relative -mt-1 h-3">
        <Handle
          label="Output black"
          value={levels.outputBlack}
          fill="#111"
          strip={outputStrip}
          onMove={(v) => {
            onChange(setOutputBlack(levels, v));
          }}
        />
        <Handle
          label="Output white"
          value={levels.outputWhite}
          fill="#eee"
          strip={outputStrip}
          onMove={(v) => {
            onChange(setOutputWhite(levels, v));
          }}
        />
      </div>
      <div className="flex items-center gap-1.5">
        <NumberField
          label="Output black value"
          value={levels.outputBlack}
          min={0}
          max={255}
          className="w-14"
          onChange={(v) => {
            onChange(setOutputBlack(levels, v));
          }}
        />
        <span className="flex-1" />
        <NumberField
          label="Output white value"
          value={levels.outputWhite}
          min={0}
          max={255}
          className="w-14"
          onChange={(v) => {
            onChange(setOutputWhite(levels, v));
          }}
        />
      </div>
    </div>
  );
}
