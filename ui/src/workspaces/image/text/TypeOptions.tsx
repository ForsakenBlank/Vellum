import {
  AlignCenter,
  AlignJustify,
  AlignLeft,
  AlignRight,
  BookType,
  Check,
  Waves,
  X,
} from "lucide-react";

import type { ImageState } from "../../../bindings/ImageState";
import type { TextAlign } from "../../../bindings/TextAlign";
import { IconButton } from "../../../components/Button";
import { runCommand } from "../../../state/commands";
import { NumberField } from "../adjust/NumberField";
import { applyText, useTextTarget } from "./textTarget";
import { cancelText, commitText, useTextSession } from "./textSession";

// the type tool's options bar: the main character settings, warp text, and commit or
// cancel while text is open. the character panel on the right has the rest.

const ALIGNS: [TextAlign, string, typeof AlignLeft][] = [
  ["left", "Align left", AlignLeft],
  ["center", "Centre", AlignCenter],
  ["right", "Align right", AlignRight],
  ["justify", "Justify", AlignJustify],
];

export function TypeOptions({
  doc,
  state,
  fail,
}: {
  doc: string;
  state: ImageState;
  fail: (err: unknown) => void;
}) {
  const target = useTextTarget(doc, state);
  const editing = useTextSession((s) => s.session?.doc === doc && s.session.typing);
  const s = target.style;
  return (
    <>
      <button
        type="button"
        onClick={() => {
          void runCommand("image.font_browser");
        }}
        className="flex h-6 max-w-44 items-center gap-1.5 rounded-md border border-line bg-raised px-2 text-xs text-fg hover:border-line-strong"
        aria-label={`Font: ${s.font.family}. Open the font browser`}
      >
        <BookType className="size-3.5 shrink-0 text-fg-muted" />
        <span className="truncate">{s.font.family}</span>
      </button>
      <label className="flex items-center gap-1.5 text-2xs text-fg-subtle">
        Size
        <NumberField
          label="Text size"
          value={Number(s.size.toFixed(1))}
          min={0.5}
          max={5000}
          onChange={(v) => {
            applyText(doc, target, { size: Math.min(5000, Math.max(0.5, v)) }, fail);
          }}
          className="w-14"
        />
        px
      </label>
      <div role="radiogroup" aria-label="Text alignment" className="flex gap-0.5">
        {ALIGNS.map(([id, label, Icon]) => (
          <IconButton
            key={id}
            size="sm"
            label={label}
            role="radio"
            aria-checked={s.align === id}
            active={s.align === id}
            icon={<Icon className="size-3.5" />}
            onClick={() => {
              applyText(doc, target, { align: id }, fail);
            }}
          />
        ))}
      </div>
      <IconButton
        size="sm"
        label="Warp text"
        command="image.text.warp"
        icon={<Waves className="size-3.5" />}
        disabled={target.kind === "defaults"}
        onClick={() => {
          void runCommand("image.text.warp");
        }}
      />
      {editing ? (
        <>
          <span className="text-2xs text-fg-subtle">
            Enter commits, Shift Enter starts a new line, Esc cancels
          </span>
          <IconButton
            size="sm"
            label="Cancel the text. Esc"
            icon={<X className="size-4" />}
            onClick={cancelText}
          />
          <IconButton
            size="sm"
            label="Commit the text. Enter"
            icon={<Check className="size-4" />}
            onClick={() => {
              commitText().catch(fail);
            }}
          />
        </>
      ) : (
        <span className="text-2xs text-fg-subtle">
          Click to type a line, drag for a paragraph box, click text to edit it or a path to type
          along it.
        </span>
      )}
    </>
  );
}
