import type { Blend } from "../../../bindings/Blend";
import type { BlendMode } from "../../../bindings/BlendMode";
import type { ColorStop } from "../../../bindings/ColorStop";
import type { GradientStop } from "../../../bindings/GradientStop";
import { NumberField } from "../adjust/NumberField";
import { GradientEditor } from "../adjust/GradientEditor";
import { fromHex, toHex } from "../geometry";
import { BLEND_MODES } from "../labels";

// the small controls the layer style dialog is made of

export function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <fieldset className="flex flex-col gap-2 border-b border-line pb-3 last:border-b-0">
      <legend className="mb-1.5 text-xs font-semibold text-fg-muted">{title}</legend>
      {children}
    </fieldset>
  );
}

/** a slider with its number beside it */
export function Slide({
  label,
  value,
  min,
  max,
  step = 1,
  unit = "",
  onChange,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  unit?: string;
  onChange: (v: number) => void;
}) {
  const clamp = (v: number) => Math.min(max, Math.max(min, v));
  return (
    <div className="flex items-center gap-2">
      <span className="w-20 shrink-0 truncate text-xs">{label}</span>
      <input
        type="range"
        aria-label={label}
        min={min}
        max={max}
        step={step}
        value={value}
        onChange={(e) => {
          onChange(Number(e.target.value));
        }}
        className="h-4 min-w-0 flex-1 cursor-pointer accent-(--accent)"
      />
      <NumberField
        label={`${label} value`}
        value={value}
        step={step}
        shown={`${String(Math.round(value * 100) / 100)}${unit}`}
        className="w-16"
        onChange={(v) => {
          onChange(clamp(v));
        }}
      />
    </div>
  );
}

export function ColorField({
  label,
  value,
  onChange,
}: {
  label: string;
  value: [number, number, number, number];
  onChange: (c: [number, number, number, number]) => void;
}) {
  return (
    <div className="flex items-center gap-2">
      <span className="w-20 shrink-0 truncate text-xs">{label}</span>
      <input
        type="color"
        aria-label={label}
        value={toHex(value)}
        onChange={(e) => {
          const rgb = fromHex(e.target.value);
          if (rgb) onChange([rgb[0], rgb[1], rgb[2], value[3]]);
        }}
        className="h-6 w-12 cursor-pointer rounded-md border border-line bg-raised p-0.5"
      />
    </div>
  );
}

/** blend mode and opacity, which every effect has */
export function BlendFields({
  label = "Blend",
  blend,
  onChange,
}: {
  label?: string;
  blend: Blend;
  onChange: (b: Blend) => void;
}) {
  return (
    <>
      <div className="flex items-center gap-2">
        <span className="w-20 shrink-0 truncate text-xs">{label}</span>
        <select
          aria-label={`${label} mode`}
          value={blend.mode}
          onChange={(e) => {
            onChange({ ...blend, mode: e.target.value as BlendMode });
          }}
          className="h-6 min-w-0 flex-1 rounded-md border border-line bg-raised px-1.5 text-xs"
        >
          {BLEND_MODES.map(([id, name]) => (
            <option key={id} value={id}>
              {name}
            </option>
          ))}
        </select>
      </div>
      <Slide
        label={`${label} opacity`}
        value={Math.round(blend.opacity * 100)}
        min={0}
        max={100}
        unit="%"
        onChange={(v) => {
          onChange({ ...blend, opacity: v / 100 });
        }}
      />
    </>
  );
}

export function Check({
  label,
  checked,
  onChange,
}: {
  label: string;
  checked: boolean;
  onChange: (v: boolean) => void;
}) {
  return (
    <label className="flex items-center gap-2 text-xs">
      <input
        type="checkbox"
        checked={checked}
        onChange={(e) => {
          onChange(e.target.checked);
        }}
        className="accent-(--accent)"
      />
      {label}
    </label>
  );
}

/** the engine's gradient stops use `at`, the editor's use `offset` */
const toEditor = (stops: ColorStop[]): GradientStop[] =>
  stops.map((s) => ({ offset: s.at, color: s.color }));
const fromEditor = (stops: GradientStop[]): ColorStop[] =>
  stops.map((s) => ({ at: s.offset, color: s.color }));

export function StyleGradient({
  label,
  stops,
  onChange,
}: {
  label: string;
  stops: ColorStop[];
  onChange: (stops: ColorStop[]) => void;
}) {
  return (
    <GradientEditor
      label={label}
      stops={toEditor(stops)}
      onChange={(next) => {
        onChange(fromEditor(next));
      }}
    />
  );
}
