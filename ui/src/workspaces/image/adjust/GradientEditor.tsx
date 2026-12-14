import { Plus, Trash2 } from "lucide-react";
import { useState } from "react";

import type { GradientStop } from "../../../bindings/GradientStop";
import { IconButton } from "../../../components/Button";
import { fromHex, toHex } from "../geometry";
import { NumberField } from "./NumberField";
import { addStop, gradientCss, moveStop, removeStop } from "./gradientMath";

/** a gradient bar with a handle for each colour stop, for gradient map and friends */
export function GradientEditor({
  label,
  stops,
  onChange,
}: {
  label: string;
  stops: GradientStop[];
  onChange: (stops: GradientStop[]) => void;
}) {
  const [selected, setSelected] = useState(0);
  const index = Math.min(selected, stops.length - 1);
  const stop = stops[index];
  return (
    <div className="flex flex-col gap-1.5">
      <div
        role="group"
        aria-label={`${label} stops`}
        className="relative h-6 rounded-md border border-line"
        style={{ background: gradientCss(stops) }}
        onDoubleClick={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          const next = addStop(stops, (e.clientX - r.left) / r.width);
          onChange(next.stops);
          setSelected(next.index);
        }}
      >
        {stops.map((s, i) => (
          <button
            key={i}
            type="button"
            aria-label={`Colour stop ${String(i + 1)} at ${String(Math.round(s.offset * 100))} percent`}
            aria-pressed={i === index}
            onClick={() => {
              setSelected(i);
            }}
            onPointerDown={(e) => {
              setSelected(i);
              e.currentTarget.setPointerCapture(e.pointerId);
            }}
            onPointerMove={(e) => {
              if (!(e.buttons & 1)) return;
              const bar = e.currentTarget.parentElement?.getBoundingClientRect();
              if (!bar) return;
              const moved = moveStop(stops, i, (e.clientX - bar.left) / bar.width);
              onChange(moved.stops);
              setSelected(moved.index);
            }}
            className={`absolute top-full size-3 -translate-x-1/2 rounded-sm border-2 ${i === index ? "border-accent" : "border-line-strong"}`}
            style={{ left: `${String(s.offset * 100)}%`, background: toHex(s.color) }}
          />
        ))}
      </div>
      {stop && (
        <div className="mt-2 flex items-center gap-1.5">
          <input
            type="color"
            aria-label={`${label} stop colour`}
            value={toHex(stop.color)}
            onChange={(e) => {
              const rgb = fromHex(e.target.value);
              if (!rgb) return;
              onChange(
                stops.map((s, i) =>
                  i === index ? { ...s, color: [rgb[0], rgb[1], rgb[2], s.color[3]] } : s,
                ),
              );
            }}
            className="h-6 w-10 cursor-pointer rounded-md border border-line bg-raised p-0.5"
          />
          <span className="flex-1 text-xs text-fg-muted">Position</span>
          <NumberField
            label={`${label} stop position`}
            value={Math.round(stop.offset * 100)}
            shown={`${String(Math.round(stop.offset * 100))}%`}
            onChange={(v) => {
              const moved = moveStop(stops, index, v / 100);
              onChange(moved.stops);
              setSelected(moved.index);
            }}
          />
          <IconButton
            size="sm"
            label="Add a colour stop in the middle of the gap"
            icon={<Plus className="size-3.5" />}
            onClick={() => {
              const next = addStop(stops, undefined);
              onChange(next.stops);
              setSelected(next.index);
            }}
          />
          <IconButton
            size="sm"
            label="Remove this colour stop"
            disabled={stops.length <= 2}
            icon={<Trash2 className="size-3.5" />}
            onClick={() => {
              onChange(removeStop(stops, index));
              setSelected(0);
            }}
          />
        </div>
      )}
    </div>
  );
}
