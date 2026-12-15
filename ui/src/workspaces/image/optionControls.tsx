import { Tooltip } from "../../components/Tooltip";

// the small controls the options bars are built from

export function Num({
  label,
  tip,
  value,
  min,
  max,
  step = 1,
  unit = "",
  onChange,
}: {
  label: string;
  tip: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  unit?: string;
  onChange: (v: number) => void;
}) {
  return (
    <Tooltip text={tip}>
      <label className="flex items-center gap-1.5 text-2xs text-fg-subtle">
        {label}
        <input
          type="range"
          min={min}
          max={max}
          step={step}
          value={value}
          aria-label={label}
          onChange={(e) => {
            onChange(Number(e.target.value));
          }}
          className="w-20 accent-(--accent)"
        />
        <input
          type="number"
          min={min}
          max={max}
          step={step}
          value={Number(value.toFixed(2))}
          aria-label={`${label} value`}
          onChange={(e) => {
            const v = Number(e.target.value);
            if (Number.isFinite(v)) onChange(Math.min(max, Math.max(min, v)));
          }}
          className="h-6 w-14 rounded-md border border-line bg-raised px-1 text-right text-xs text-fg tabular-nums"
        />
        {unit && <span className="-ml-1 text-xs text-fg-subtle">{unit}</span>}
      </label>
    </Tooltip>
  );
}

export function Check({
  label,
  tip,
  checked,
  onChange,
}: {
  label: string;
  tip: string;
  checked: boolean;
  onChange: (v: boolean) => void;
}) {
  return (
    <Tooltip text={tip}>
      <label className="flex items-center gap-1 text-xs text-fg-muted">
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
    </Tooltip>
  );
}

export function Pick<T extends string>({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: T;
  options: [T, string][];
  onChange: (v: T) => void;
}) {
  return (
    <div
      role="radiogroup"
      aria-label={label}
      className="flex rounded-md border border-line bg-raised p-0.5"
    >
      {options.map(([id, text]) => (
        <button
          key={id}
          type="button"
          role="radio"
          aria-checked={value === id}
          onClick={() => {
            onChange(id);
          }}
          className={`h-5 rounded-sm px-2 text-2xs ${value === id ? "bg-accent-soft text-accent-text" : "text-fg-muted hover:text-fg"}`}
        >
          {text}
        </button>
      ))}
    </div>
  );
}
