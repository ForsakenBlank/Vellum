import type { ExportOptions } from "../../../bindings/ExportOptions";
import type { SizeUnit } from "../../../bindings/SizeUnit";
import { Tooltip } from "../../../components/Tooltip";
import { useSettings } from "../../../state/settings";
import { type ExportDraft, FORMATS } from "./exportSettings";
import { Num, Row } from "./formControls";

// the format, quality, export to a size and background controls that export as, export
// layers and export artboards all share

export function ExportFields({
  draft,
  onChange,
  depth,
  profile,
}: {
  draft: ExportDraft;
  onChange: (next: ExportDraft) => void;
  /** the picture's bit depth, for the 16 bit note */
  depth: string;
  profile: string | null;
}) {
  const settings = useSettings((s) => s.settings?.export);
  const { options, fit, amount, unit } = draft;
  const patch = (p: Partial<ExportOptions>) => {
    onChange({ ...draft, options: { ...options, ...p } });
  };
  const lossy = options.format !== "png";
  const flat = options.format === "jpeg" || options.format === "avif";
  const presets = settings?.presets ?? [];
  return (
    <>
      <div role="radiogroup" aria-label="Format" className="grid grid-cols-4 gap-1">
        {FORMATS.map(([id, name, hint]) => (
          <Tooltip key={id} text={hint}>
            <button
              type="button"
              role="radio"
              aria-checked={options.format === id}
              onClick={() => {
                patch({ format: id });
              }}
              className={`rounded-md border px-2 py-1.5 text-sm ${options.format === id ? "border-accent bg-accent-soft text-accent-text" : "border-line text-fg-muted hover:bg-elevated"}`}
            >
              {name}
            </button>
          </Tooltip>
        ))}
      </div>
      <p className="text-xs text-fg-subtle">
        {FORMATS.find((f) => f[0] === options.format)?.[2]}
        {options.format === "png" && depth !== "u8" && !fit
          ? " This picture will be saved at 16 bits."
          : ""}
      </p>
      {lossy && !fit && (
        <Row label="Quality">
          <input
            type="range"
            min={1}
            max={100}
            value={options.quality}
            aria-label="Quality"
            onChange={(e) => {
              patch({ quality: Number(e.target.value) });
            }}
            className="w-40 accent-(--accent)"
          />
          <span className="w-8 text-right text-xs tabular-nums">{options.quality}</span>
        </Row>
      )}
      <label className="flex items-center gap-2 text-sm">
        <input
          type="checkbox"
          checked={fit}
          onChange={(e) => {
            onChange({ ...draft, fit: e.target.checked });
          }}
          className="accent-(--accent)"
        />
        Fit under a size
      </label>
      {fit && (
        <div className="flex flex-col gap-2 pl-6">
          <div className="flex items-center gap-1.5">
            <Num
              label="Size"
              value={amount}
              min={0.01}
              onChange={(v) => {
                onChange({ ...draft, amount: v });
              }}
            />
            <select
              aria-label="Size unit"
              value={unit}
              onChange={(e) => {
                onChange({ ...draft, unit: e.target.value as SizeUnit });
              }}
              className="h-(--row) rounded-md border border-line bg-raised px-1"
            >
              <option value="MB">MB</option>
              <option value="MiB">MiB</option>
            </select>
          </div>
          <div className="flex flex-wrap gap-1">
            {presets.map((p) => (
              <Tooltip key={p.id} text={p.note || `${String(p.amount)} ${p.unit}`}>
                <button
                  type="button"
                  onClick={() => {
                    onChange({ ...draft, amount: p.amount, unit: p.unit });
                  }}
                  className="rounded-md border border-line px-2 py-0.5 text-xs text-fg-muted hover:bg-elevated"
                >
                  {p.label}
                </button>
              </Tooltip>
            ))}
          </div>
          <p className="text-2xs text-fg-subtle">
            The best quality that fits is found first; if even a low quality is too big, the picture
            is made smaller.
          </p>
        </div>
      )}
      {flat && (
        <Row label="Behind see through pixels">
          <input
            type="color"
            aria-label="Background colour"
            value={`#${options.background
              .map((v) =>
                Math.round(v * 255)
                  .toString(16)
                  .padStart(2, "0"),
              )
              .join("")}`}
            onChange={(e) => {
              const hex = e.target.value.slice(1);
              patch({
                background: [0, 2, 4].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255) as [
                  number,
                  number,
                  number,
                ],
              });
            }}
            className="h-7 w-12 rounded-md border border-line bg-raised"
          />
        </Row>
      )}
      {profile && options.format !== "avif" && (
        <label className="flex items-center gap-2 text-sm">
          <input
            type="checkbox"
            checked={options.embedProfile}
            onChange={(e) => {
              patch({ embedProfile: e.target.checked });
            }}
            className="accent-(--accent)"
          />
          {`Keep the colour profile (${profile})`}
        </label>
      )}
    </>
  );
}
