import { useState } from "react";

const field =
  "h-6 rounded-md border border-line bg-raised px-1.5 text-right text-xs tabular-nums text-fg";

/** a number box that lets you type "-" or "1." on the way to a value */
export function NumberField({
  label,
  value,
  min,
  max,
  step = 1,
  shown,
  onChange,
  className = "w-16",
}: {
  label: string;
  value: number;
  min?: number;
  max?: number;
  step?: number;
  shown?: string;
  onChange: (v: number) => void;
  className?: string;
}) {
  const [text, setText] = useState<string | null>(null);
  return (
    <input
      type="text"
      inputMode="decimal"
      aria-label={label}
      value={text ?? shown ?? String(value)}
      min={min}
      max={max}
      step={step}
      onFocus={(e) => {
        e.currentTarget.select();
      }}
      onChange={(e) => {
        setText(e.target.value);
        const n = Number(e.target.value);
        if (e.target.value.trim() !== "" && Number.isFinite(n)) onChange(n);
      }}
      onBlur={() => {
        setText(null);
      }}
      onKeyDown={(e) => {
        if (e.key === "ArrowUp" || e.key === "ArrowDown") {
          e.preventDefault();
          const delta = (e.key === "ArrowUp" ? 1 : -1) * step * (e.shiftKey ? 10 : 1);
          setText(null);
          onChange(value + delta);
        }
      }}
      className={`${field} ${className}`}
    />
  );
}
