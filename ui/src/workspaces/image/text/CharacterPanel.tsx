import {
  AlignCenter,
  AlignJustify,
  AlignLeft,
  AlignRight,
  BookType,
  RotateCcw,
} from "lucide-react";
import { useEffect, useState } from "react";

import type { ImageState } from "../../../bindings/ImageState";
import type { TextAlign } from "../../../bindings/TextAlign";
import type { TextLayer } from "../../../bindings/TextLayer";
import { IconButton } from "../../../components/Button";
import { Tooltip } from "../../../components/Tooltip";
import { runCommand } from "../../../state/commands";
import { NumberField } from "../adjust/NumberField";
import { fromHex, toHex } from "../geometry";
import { GENERIC_FAMILIES, nearestStyle, useFonts } from "./fonts";
import { featureList, featureName, featureOn } from "./textModel";
import { applyText, useTextTarget } from "./textTarget";

// the character and paragraph panels in one: font, style, size, leading, tracking,
// kerning, colour, alignment, indents, paragraph spacing, opentype features and variable
// font axes. they change the text being typed, else the picked text layer, else what new
// text will start with. a text layer has one style throughout, so changes apply to all of it.

const ALIGNS: [TextAlign, string, typeof AlignLeft][] = [
  ["left", "Align left", AlignLeft],
  ["center", "Centre", AlignCenter],
  ["right", "Align right", AlignRight],
  ["justify", "Justify: spread full lines of a paragraph box to both edges", AlignJustify],
];

function Row({ label, tip, children }: { label: string; tip?: string; children: React.ReactNode }) {
  const body = (
    <div className="flex items-center gap-2">
      <span className="w-24 shrink-0 text-2xs text-fg-subtle">{label}</span>
      <div className="flex min-w-0 flex-1 items-center gap-1.5">{children}</div>
    </div>
  );
  return tip ? <Tooltip text={tip}>{body}</Tooltip> : body;
}

function Slider({
  label,
  value,
  min,
  max,
  step = 1,
  onChange,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  onChange: (v: number) => void;
}) {
  return (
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
      className="min-w-0 flex-1 accent-(--accent)"
    />
  );
}

const clampTo = (lo: number, hi: number) => (v: number) => Math.min(hi, Math.max(lo, v));

export function CharacterPanel({
  doc,
  state,
  fail,
}: {
  doc: string;
  state: ImageState;
  fail: (err: unknown) => void;
}) {
  const target = useTextTarget(doc, state);
  const families = useFonts((s) => s.families);
  const load = useFonts((s) => s.load);
  const noteRecent = useFonts((s) => s.noteRecent);
  const [familyText, setFamilyText] = useState<string | null>(null);
  useEffect(() => {
    void load();
  }, [load]);

  const s = target.style;
  const apply = (patch: Partial<TextLayer>) => {
    applyText(doc, target, patch, fail);
  };
  const family = families?.find((f) => f.name.toLowerCase() === s.font.family.toLowerCase());
  const known = family !== undefined || GENERIC_FAMILIES.includes(s.font.family);
  const pickFamily = (name: string) => {
    const f = families?.find((x) => x.name.toLowerCase() === name.toLowerCase());
    if (!f && !GENERIC_FAMILIES.includes(name)) return false;
    const style = nearestStyle(f, s.font.weight, s.font.italic);
    // axes belong to a family, so they are dropped when it changes
    apply({
      font: { family: f?.name ?? name, weight: style.weight, italic: style.italic },
      variations: {},
    });
    noteRecent(f?.name ?? name);
    return true;
  };
  const styles = family?.styles ?? [
    ...[100, 200, 300, 400, 500, 600, 700, 800, 900].map((w) => ({
      weight: w,
      italic: false,
      name: String(w),
    })),
    { weight: 400, italic: true, name: "Italic" },
    { weight: 700, italic: true, name: "Bold Italic" },
  ];
  const styleValue = `${String(s.font.weight)}-${s.font.italic ? "i" : "n"}`;
  const kerning = featureOn(s.features, "kern");
  const features = featureList(family?.features ?? []).filter((f) => f !== "kern");
  const p = s.paragraph;
  const heading =
    target.kind === "session"
      ? "Changes the text you are typing"
      : target.kind === "layer"
        ? "Changes the picked text layer"
        : "Changes what new text starts with";

  return (
    <section
      id="character-panel"
      aria-label="Character and paragraph"
      className="flex flex-col gap-2 border-b border-line p-2.5"
    >
      <div className="flex items-center gap-1">
        <h3 className="flex-1 text-xs font-medium text-fg-muted">Character</h3>
        <IconButton
          size="sm"
          label="Browse fonts and download Google Fonts"
          command="image.font_browser"
          icon={<BookType className="size-3.5" />}
          onClick={() => {
            void runCommand("image.font_browser");
          }}
        />
      </div>
      <p className="-mt-1.5 text-2xs text-fg-subtle">{heading}</p>
      <Row label="Font">
        <input
          type="text"
          aria-label="Font family"
          list={`fonts-${doc}`}
          value={familyText ?? s.font.family}
          onChange={(e) => {
            setFamilyText(e.target.value);
            if (pickFamily(e.target.value)) setFamilyText(null);
          }}
          onBlur={() => {
            setFamilyText(null);
          }}
          className={`h-6 min-w-0 flex-1 rounded-md border bg-raised px-1.5 text-xs text-fg ${known ? "border-line" : "border-danger"}`}
        />
        <datalist id={`fonts-${doc}`}>
          {GENERIC_FAMILIES.map((f) => (
            <option key={f} value={f} />
          ))}
          {families?.map((f) => (
            <option key={f.name} value={f.name} />
          ))}
        </datalist>
      </Row>
      {!known && families && (
        <p className="text-2xs text-danger">
          {s.font.family} is not installed. The text keeps its last look until you pick another font
          or download this one in the font browser.
        </p>
      )}
      <Row label="Style">
        <select
          aria-label="Font style"
          value={styleValue}
          onChange={(e) => {
            const [w, i] = e.target.value.split("-");
            apply({ font: { ...s.font, weight: Number(w), italic: i === "i" } });
          }}
          className="h-6 min-w-0 flex-1 rounded-md border border-line bg-raised px-1 text-xs text-fg"
        >
          {styles.map((st) => (
            <option
              key={`${String(st.weight)}-${st.italic ? "i" : "n"}`}
              value={`${String(st.weight)}-${st.italic ? "i" : "n"}`}
            >
              {st.name}
            </option>
          ))}
          {!styles.some((st) => st.weight === s.font.weight && st.italic === s.font.italic) && (
            <option
              value={styleValue}
            >{`${String(s.font.weight)}${s.font.italic ? " Italic" : ""}`}</option>
          )}
        </select>
      </Row>
      <Row label="Size" tip="Text size in pixels">
        <Slider
          label="Size"
          value={Math.min(s.size, 400)}
          min={1}
          max={400}
          onChange={(v) => {
            apply({ size: v });
          }}
        />
        <NumberField
          label="Size value"
          value={Number(s.size.toFixed(1))}
          min={0.5}
          max={5000}
          onChange={(v) => {
            apply({ size: clampTo(0.5, 5000)(v) });
          }}
        />
      </Row>
      <Row label="Leading" tip="Space between lines, in pixels. Auto is 1.2 times the size">
        <label className="flex items-center gap-1 text-2xs text-fg-muted">
          <input
            type="checkbox"
            aria-label="Automatic leading"
            checked={s.leading === null}
            onChange={(e) => {
              apply({ leading: e.target.checked ? null : Math.round(s.size * 1.2) });
            }}
            className="accent-(--accent)"
          />
          Auto
        </label>
        <span className="flex-1" />
        <NumberField
          label="Leading"
          value={Number((s.leading ?? s.size * 1.2).toFixed(1))}
          min={0}
          max={10000}
          onChange={(v) => {
            apply({ leading: clampTo(0, 10000)(v) });
          }}
        />
      </Row>
      <Row label="Tracking" tip="Space added between every letter, in thousandths of an em">
        <Slider
          label="Tracking"
          value={s.tracking}
          min={-200}
          max={1000}
          step={5}
          onChange={(v) => {
            apply({ tracking: v });
          }}
        />
        <NumberField
          label="Tracking value"
          value={s.tracking}
          min={-1000}
          max={10000}
          onChange={(v) => {
            apply({ tracking: clampTo(-1000, 10000)(v) });
          }}
        />
      </Row>
      <Row
        label="Kerning"
        tip="Metrics uses the pairs the font designer spaced; none spaces every letter by its own width"
      >
        <select
          aria-label="Kerning"
          value={kerning ? "metrics" : "none"}
          onChange={(e) => {
            apply({ features: { ...s.features, kern: e.target.value === "metrics" ? 1 : 0 } });
          }}
          className="h-6 min-w-0 flex-1 rounded-md border border-line bg-raised px-1 text-xs text-fg"
        >
          <option value="metrics">Metrics</option>
          <option value="none">None</option>
        </select>
      </Row>
      <Row label="Colour">
        <input
          type="color"
          aria-label="Text colour"
          value={toHex([s.color[0], s.color[1], s.color[2]])}
          onChange={(e) => {
            const rgb = fromHex(e.target.value);
            if (rgb) apply({ color: [rgb[0], rgb[1], rgb[2], s.color[3]] });
          }}
          className="h-6 w-10 cursor-pointer rounded-md border border-line bg-raised"
        />
        <span className="flex-1" />
        <NumberField
          label="Text opacity"
          value={Math.round(s.color[3] * 100)}
          min={0}
          max={100}
          onChange={(v) => {
            apply({ color: [s.color[0], s.color[1], s.color[2], clampTo(0, 100)(v) / 100] });
          }}
          className="w-12"
        />
        <span className="text-2xs text-fg-subtle">%</span>
      </Row>

      <h3 className="pt-1 text-xs font-medium text-fg-muted">Paragraph</h3>
      <div role="radiogroup" aria-label="Alignment" className="flex gap-0.5">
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
              apply({ align: id });
            }}
          />
        ))}
      </div>
      {(
        [
          ["indentLeft", "Indent left", "Space before every line"],
          ["indentRight", "Indent right", "Space after every line in a paragraph box"],
          [
            "indentFirst",
            "First line",
            "Extra indent for the first line of each paragraph. Negative hangs it out",
          ],
          ["spaceBefore", "Space before", "Space above each paragraph after the first"],
          ["spaceAfter", "Space after", "Space below each paragraph before the next"],
        ] as const
      ).map(([key, label, tip]) => (
        <Row key={key} label={label} tip={tip}>
          <span className="flex-1" />
          <NumberField
            label={label}
            value={p[key]}
            min={-2000}
            max={2000}
            onChange={(v) => {
              apply({ paragraph: { ...p, [key]: clampTo(-2000, 2000)(v) } });
            }}
          />
          <span className="text-2xs text-fg-subtle">px</span>
        </Row>
      ))}

      {features.length > 0 && (
        <>
          <h3 className="pt-1 text-xs font-medium text-fg-muted">OpenType</h3>
          <div className="grid grid-cols-2 gap-x-2 gap-y-1">
            {features.map((tag) => (
              <label
                key={tag}
                className="flex min-w-0 items-center gap-1 text-2xs text-fg-muted"
                title={tag}
              >
                <input
                  type="checkbox"
                  checked={featureOn(s.features, tag)}
                  onChange={(e) => {
                    apply({ features: { ...s.features, [tag]: e.target.checked ? 1 : 0 } });
                  }}
                  className="accent-(--accent)"
                />
                <span className="truncate">{featureName(tag)}</span>
              </label>
            ))}
          </div>
        </>
      )}

      {family && family.axes.length > 0 && (
        <>
          <div className="flex items-center gap-1 pt-1">
            <h3 className="flex-1 text-xs font-medium text-fg-muted">Variable font</h3>
            <IconButton
              size="sm"
              label="Put every axis back to the font's default"
              icon={<RotateCcw className="size-3.5" />}
              onClick={() => {
                apply({ variations: {} });
              }}
            />
          </div>
          {family.axes.map((axis) => {
            const value = s.variations[axis.tag] ?? axis.default;
            return (
              <Row
                key={axis.tag}
                label={axis.name}
                tip={`The ${axis.tag} axis, ${String(axis.min)} to ${String(axis.max)}`}
              >
                <Slider
                  label={axis.name}
                  value={value}
                  min={axis.min}
                  max={axis.max}
                  step={(axis.max - axis.min) / 200 || 1}
                  onChange={(v) => {
                    apply({ variations: { ...s.variations, [axis.tag]: v } });
                  }}
                />
                <NumberField
                  label={`${axis.name} value`}
                  value={Number(value.toFixed(1))}
                  min={axis.min}
                  max={axis.max}
                  onChange={(v) => {
                    apply({
                      variations: { ...s.variations, [axis.tag]: clampTo(axis.min, axis.max)(v) },
                    });
                  }}
                  className="w-14"
                />
              </Row>
            );
          })}
        </>
      )}
    </section>
  );
}
