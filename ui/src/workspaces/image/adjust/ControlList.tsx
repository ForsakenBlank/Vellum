import { RotateCcw } from "lucide-react";
import type { GradientStop } from "../../../bindings/GradientStop";
import type { ParamKind } from "../../../bindings/ParamKind";
import type { ParamValue } from "../../../bindings/ParamValue";
import { IconButton } from "../../../components/Button";
import { Switch } from "../../../components/Switch";
import { fromHex, toHex } from "../geometry";
import {
  type Control,
  type Params,
  currentValue,
  defaultValue,
  fitNumber,
  formatNumber,
  isDefault,
  numberPatch,
} from "./controls";
import { CurveEditor } from "./CurveEditor";
import { GradientEditor } from "./GradientEditor";
import { NumberField } from "./NumberField";

function SliderRow({
  control,
  kind,
  value,
  changed,
  onChange,
  onReset,
}: {
  control: Control;
  kind: Extract<ParamKind, { type: "float" | "int" }>;
  value: number;
  changed: boolean;
  onChange: (v: number) => void;
  onReset: () => void;
}) {
  const step = kind.type === "float" ? kind.step : 1;
  return (
    <div className="flex flex-col gap-0.5" data-testid={`control-${control.id}`}>
      <div className="flex items-center gap-1">
        <label htmlFor={`adj-${control.id}`} className="min-w-0 flex-1 truncate text-xs">
          {control.label}
        </label>
        {changed && (
          <IconButton
            size="sm"
            label={`Reset ${control.label}`}
            icon={<RotateCcw className="size-3" />}
            onClick={onReset}
          />
        )}
        <NumberField
          label={`${control.label} value`}
          value={value}
          step={step}
          shown={formatNumber(kind, value)}
          onChange={(v) => {
            onChange(fitNumber(kind, v));
          }}
        />
      </div>
      <input
        id={`adj-${control.id}`}
        type="range"
        min={kind.min}
        max={kind.max}
        step={step}
        value={value}
        onChange={(e) => {
          onChange(fitNumber(kind, Number(e.target.value)));
        }}
        onDoubleClick={onReset}
        className="h-4 w-full cursor-pointer accent-(--accent)"
      />
    </div>
  );
}

function Labelled({
  control,
  changed,
  onReset,
  children,
}: {
  control: Control;
  changed: boolean;
  onReset: () => void;
  children: React.ReactNode;
}) {
  return (
    <div className="flex items-center gap-1.5" data-testid={`control-${control.id}`}>
      <span className="min-w-0 flex-1 truncate text-xs">{control.label}</span>
      {changed && (
        <IconButton
          size="sm"
          label={`Reset ${control.label}`}
          icon={<RotateCcw className="size-3" />}
          onClick={onReset}
        />
      )}
      {children}
    </div>
  );
}

/** one control for one parameter, whatever kind it is */
export function ControlRow({
  control,
  params,
  onPatch,
  histogram,
}: {
  control: Control;
  params: Params;
  onPatch: (patch: Params) => void;
  histogram?: number[] | undefined;
}) {
  const value = currentValue(control, params);
  const changed = !isDefault(control, params);
  const reset = () => {
    onPatch({ [control.id]: defaultValue(control.kind) });
  };
  const set = (v: ParamValue) => {
    onPatch({ [control.id]: v });
  };
  const kind = control.kind;
  switch (kind.type) {
    case "float":
    case "int":
      return (
        <SliderRow
          control={control}
          kind={kind}
          value={value.type === "float" || value.type === "int" ? value.value : kind.default}
          changed={changed}
          onChange={(v) => {
            onPatch(numberPatch(control, v));
          }}
          onReset={reset}
        />
      );
    case "bool":
      return (
        <Labelled control={control} changed={false} onReset={reset}>
          <Switch
            label={control.label}
            checked={value.type === "bool" && value.value}
            onCheckedChange={(v) => {
              set({ type: "bool", value: v });
            }}
          />
        </Labelled>
      );
    case "choice":
      return (
        <Labelled control={control} changed={false} onReset={reset}>
          <select
            aria-label={control.label}
            value={value.type === "choice" ? value.value : kind.default}
            onChange={(e) => {
              set({ type: "choice", value: e.target.value });
            }}
            className="h-6 max-w-36 rounded-md border border-line bg-raised px-1.5 text-xs"
          >
            {kind.options.map((o) => (
              <option key={o.id} value={o.id}>
                {o.label}
              </option>
            ))}
          </select>
        </Labelled>
      );
    case "color": {
      const c = value.type === "color" ? value.value : kind.default;
      return (
        <Labelled control={control} changed={changed} onReset={reset}>
          <input
            type="color"
            aria-label={control.label}
            value={toHex(c)}
            onChange={(e) => {
              const rgb = fromHex(e.target.value);
              if (rgb) set({ type: "color", value: [rgb[0], rgb[1], rgb[2], c[3]] });
            }}
            className="h-6 w-10 cursor-pointer rounded-md border border-line bg-raised p-0.5"
          />
        </Labelled>
      );
    }
    case "point": {
      const p = value.type === "point" ? value.value : kind.default;
      return (
        <Labelled control={control} changed={changed} onReset={reset}>
          {(["X", "Y"] as const).map((axis, i) => (
            <NumberField
              key={axis}
              label={`${control.label} ${axis}`}
              value={i === 0 ? p[0] : p[1]}
              className="w-14"
              onChange={(v) => {
                set({ type: "point", value: i === 0 ? [v, p[1]] : [p[0], v] });
              }}
            />
          ))}
        </Labelled>
      );
    }
    case "matrix": {
      const m = value.type === "matrix" ? value.value : kind.default;
      return (
        <div className="flex flex-col gap-1" data-testid={`control-${control.id}`}>
          <span className="text-xs">{control.label}</span>
          <div className="grid grid-cols-3 gap-1">
            {m.map((cell, i) => (
              <NumberField
                key={i}
                label={`${control.label} row ${String(Math.floor(i / 3) + 1)} column ${String((i % 3) + 1)}`}
                value={cell}
                step={0.05}
                className="w-full"
                onChange={(v) => {
                  const next = [...m];
                  next[i] = v;
                  set({ type: "matrix", value: next as typeof m });
                }}
              />
            ))}
          </div>
        </div>
      );
    }
    case "gradient": {
      const stops: GradientStop[] = value.type === "gradient" ? value.value : kind.default;
      return (
        <div className="flex flex-col gap-1" data-testid={`control-${control.id}`}>
          <span className="text-xs">{control.label}</span>
          <GradientEditor
            label={control.label}
            stops={stops}
            onChange={(next) => {
              set({ type: "gradient", value: next });
            }}
          />
        </div>
      );
    }
    case "curve": {
      const points = value.type === "curve" ? value.value : kind.default;
      return (
        <div className="flex flex-col gap-1" data-testid={`control-${control.id}`}>
          <span className="text-xs">{control.label}</span>
          <CurveEditor
            curves={[{ id: control.id, label: control.label, color: "#cfcfcf", points }]}
            histograms={{ [control.id]: histogram }}
            onChange={(_, next) => {
              set({ type: "curve", value: next });
            }}
          />
        </div>
      );
    }
  }
}

/** a stack of controls for one list of parameters */
export function ControlList({
  controls,
  params,
  onPatch,
}: {
  controls: readonly Control[];
  params: Params;
  onPatch: (patch: Params) => void;
}) {
  return (
    <div className="flex flex-col gap-2">
      {controls.map((c) => (
        <ControlRow key={c.id} control={c} params={params} onPatch={onPatch} />
      ))}
    </div>
  );
}
