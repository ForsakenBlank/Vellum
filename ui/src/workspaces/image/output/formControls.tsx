// small form pieces the size and export dialogs share

const field = "h-(--row) rounded-md border border-line bg-raised px-2 text-right tabular-nums";

export function Row({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <label className="flex items-center justify-between gap-3 text-sm">
      {label}
      <span className="flex items-center gap-1.5">{children}</span>
    </label>
  );
}

export function Num({
  value,
  onChange,
  min = 1,
  max = 300000,
  label,
}: {
  value: number;
  onChange: (v: number) => void;
  min?: number;
  max?: number;
  label: string;
}) {
  return (
    <input
      type="number"
      aria-label={label}
      min={min}
      max={max}
      value={Number.isFinite(value) ? Number(value.toFixed(2)) : 0}
      onChange={(e) => {
        const v = Number(e.target.value);
        if (Number.isFinite(v)) onChange(v);
      }}
      className={`${field} w-24`}
    />
  );
}
