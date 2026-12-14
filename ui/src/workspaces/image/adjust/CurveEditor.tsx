import { RotateCcw } from "lucide-react";
import { useRef, useState } from "react";

import { IconButton } from "../../../components/Button";
import {
  type CurvePoint,
  addPoint,
  curvePath,
  fromLevel,
  hitTest,
  histogramPath,
  identityCurve,
  isIdentity,
  movePoint,
  removePoint,
  toLevel,
} from "./curveMath";
import { NumberField } from "./NumberField";

export interface CurveChannel {
  id: string;
  label: string;
  /** the colour of its line and histogram */
  color: string;
  points: CurvePoint[];
}

const SIZE = 256;
/** how close a press must be to a point to grab it, in screen pixels */
const GRAB = 9;

/** the curves graph: click to add a point, drag to move it, double click or Delete to
 * remove it, arrow keys to nudge. one tab per channel, with the histogram behind. */
export function CurveEditor({
  curves,
  histograms = {},
  onChange,
}: {
  curves: CurveChannel[];
  histograms?: Record<string, number[] | undefined>;
  onChange: (channel: string, points: CurvePoint[]) => void;
}) {
  const [channelId, setChannelId] = useState(curves[0]?.id ?? "");
  const [selected, setSelected] = useState(0);
  const dragging = useRef<number | null>(null);
  const svg = useRef<SVGSVGElement>(null);
  const channel = curves.find((c) => c.id === channelId) ?? curves[0];
  if (!channel) return null;
  const points = channel.points;
  const index = Math.min(selected, points.length - 1);
  const point = points[index];

  const commit = (next: CurvePoint[], at: number) => {
    onChange(channel.id, next);
    setSelected(at);
  };
  const toValue = (e: { clientX: number; clientY: number }): [number, number] => {
    const r = svg.current?.getBoundingClientRect();
    if (!r || r.width === 0) return [0, 0];
    return [(e.clientX - r.left) / r.width, 1 - (e.clientY - r.top) / r.height];
  };
  const radius = () => {
    const r = svg.current?.getBoundingClientRect();
    return GRAB / Math.max(r?.width ?? SIZE, 1);
  };

  return (
    <div className="flex flex-col gap-1.5" data-testid="curve-editor">
      {curves.length > 1 && (
        <div role="radiogroup" aria-label="Channel" className="flex gap-1">
          {curves.map((c) => (
            <button
              key={c.id}
              type="button"
              role="radio"
              aria-checked={c.id === channel.id}
              onClick={() => {
                setChannelId(c.id);
                setSelected(0);
              }}
              className={`flex h-6 flex-1 items-center justify-center gap-1 rounded-md border text-xs ${
                c.id === channel.id
                  ? "border-accent bg-accent-soft text-accent-text"
                  : "border-line text-fg-muted hover:bg-elevated"
              }`}
            >
              <span className="size-2 rounded-full" style={{ background: c.color }} />
              {c.label}
              {!isIdentity(c.points) && <span className="sr-only"> (changed)</span>}
            </button>
          ))}
        </div>
      )}
      <svg
        ref={svg}
        data-testid="curve-graph"
        viewBox={`0 0 ${String(SIZE)} ${String(SIZE)}`}
        role="group"
        aria-label={`${channel.label} curve. Click to add a point, drag to move it, Delete removes the selected point, arrow keys nudge it.`}
        tabIndex={0}
        className="aspect-square w-full touch-none rounded-md border border-line bg-canvas outline-none focus-visible:border-accent"
        onPointerDown={(e) => {
          if (e.button !== 0) return;
          e.currentTarget.setPointerCapture(e.pointerId);
          e.currentTarget.focus({ preventScroll: true });
          const [x, y] = toValue(e);
          const hit = hitTest(points, x, y, radius());
          if (hit >= 0) {
            dragging.current = hit;
            setSelected(hit);
            return;
          }
          const added = addPoint(points, x, y);
          dragging.current = added.index;
          commit(added.points, added.index);
        }}
        onPointerMove={(e) => {
          const at = dragging.current;
          if (at === null || !(e.buttons & 1)) return;
          const [x, y] = toValue(e);
          const moved = movePoint(points, at, x, y);
          commit(moved.points, moved.index);
        }}
        onPointerUp={() => {
          dragging.current = null;
        }}
        onPointerCancel={() => {
          dragging.current = null;
        }}
        onDoubleClick={(e) => {
          const [x, y] = toValue(e);
          const hit = hitTest(points, x, y, radius());
          if (hit < 0) return;
          const gone = removePoint(points, hit);
          commit(gone.points, gone.index);
        }}
        onKeyDown={(e) => {
          if (!point) return;
          const step = (e.shiftKey ? 10 : 1) / 255;
          if (e.key === "Delete" || e.key === "Backspace") {
            e.preventDefault();
            const gone = removePoint(points, index);
            commit(gone.points, gone.index);
            return;
          }
          const dx = e.key === "ArrowRight" ? step : e.key === "ArrowLeft" ? -step : 0;
          const dy = e.key === "ArrowUp" ? step : e.key === "ArrowDown" ? -step : 0;
          if (dx === 0 && dy === 0) return;
          e.preventDefault();
          const moved = movePoint(points, index, point[0] + dx, point[1] + dy);
          commit(moved.points, moved.index);
        }}
      >
        {histograms[channel.id] && (
          <path
            d={histogramPath(histograms[channel.id] ?? [], SIZE, SIZE)}
            fill={channel.color}
            opacity={0.28}
          />
        )}
        {[0.25, 0.5, 0.75].map((g) => (
          <g key={g} stroke="currentColor" opacity={0.12}>
            <line x1={g * SIZE} y1={0} x2={g * SIZE} y2={SIZE} />
            <line x1={0} y1={g * SIZE} x2={SIZE} y2={g * SIZE} />
          </g>
        ))}
        <line
          x1={0}
          y1={SIZE}
          x2={SIZE}
          y2={0}
          stroke="currentColor"
          opacity={0.25}
          strokeDasharray="3 3"
        />
        <path d={curvePath(points, SIZE)} fill="none" stroke={channel.color} strokeWidth={1.75} />
        {points.map((p, i) => (
          <circle
            key={i}
            data-testid="curve-point"
            cx={p[0] * SIZE}
            cy={(1 - p[1]) * SIZE}
            r={i === index ? 5 : 3.5}
            fill={i === index ? channel.color : "var(--surface-0)"}
            stroke={channel.color}
            strokeWidth={1.5}
          />
        ))}
      </svg>
      <div className="flex items-center gap-1.5">
        <span className="text-xs text-fg-muted">Input</span>
        <NumberField
          label="Input"
          value={point ? toLevel(point[0]) : 0}
          min={0}
          max={255}
          onChange={(v) => {
            if (!point) return;
            const moved = movePoint(points, index, fromLevel(v), point[1]);
            commit(moved.points, moved.index);
          }}
          className="w-12"
        />
        <span className="ml-1 text-xs text-fg-muted">Output</span>
        <NumberField
          label="Output"
          value={point ? toLevel(point[1]) : 0}
          min={0}
          max={255}
          onChange={(v) => {
            if (!point) return;
            const moved = movePoint(points, index, point[0], fromLevel(v));
            commit(moved.points, moved.index);
          }}
          className="w-12"
        />
        <span className="flex-1" />
        <IconButton
          size="sm"
          label={`Reset the ${channel.label} curve`}
          disabled={isIdentity(points)}
          icon={<RotateCcw className="size-3.5" />}
          onClick={() => {
            commit(identityCurve(), 0);
          }}
        />
      </div>
    </div>
  );
}
