import type { GradientKind } from "../../../bindings/GradientKind";
import type { IRect } from "../../../bindings/IRect";
import type { LayerStyle } from "../../../bindings/LayerStyle";
import type { Pattern } from "../../../bindings/Pattern";
import type { StrokePosition } from "../../../bindings/StrokePosition";
import { Button } from "../../../components/Button";
import { BlendFields, Check, ColorField, Section, Slide, StyleGradient } from "./StyleControls";
import { type EffectKey, alignGradient, patchEffect } from "./styleModel";

const KINDS: [GradientKind, string][] = [
  ["linear", "Linear"],
  ["radial", "Radial"],
  ["angle", "Angle"],
  ["reflected", "Reflected"],
  ["diamond", "Diamond"],
];

const POSITIONS: [StrokePosition, string][] = [
  ["outside", "Outside"],
  ["inside", "Inside"],
  ["center", "Centre"],
];

interface Props {
  style: LayerStyle;
  effect: EffectKey;
  patterns: readonly Pattern[];
  /** where the layer's pixels are, for aligning a gradient with it */
  layer: IRect;
  canvas: { width: number; height: number };
  onChange: (style: LayerStyle) => void;
}

/** the settings on the right of the dialog, for whichever effect is picked on the left */
export function EffectSettings({ style, effect, patterns, layer, canvas, onChange }: Props) {
  const patch = <K extends EffectKey>(key: K, p: Partial<NonNullable<LayerStyle[K]>>) => {
    onChange(patchEffect(style, key, p));
  };

  switch (effect) {
    case "dropShadow":
    case "innerShadow": {
      const s = style[effect];
      if (!s) return null;
      const inner = effect === "innerShadow";
      return (
        <Section title={inner ? "Inner shadow" : "Drop shadow"}>
          <BlendFields
            blend={s.blend}
            onChange={(blend) => {
              patch(effect, { blend });
            }}
          />
          <ColorField
            label="Colour"
            value={s.color}
            onChange={(color) => {
              patch(effect, { color });
            }}
          />
          <Slide
            label="Angle"
            value={s.angle}
            min={0}
            max={360}
            unit="°"
            onChange={(angle) => {
              patch(effect, { angle });
            }}
          />
          <Slide
            label="Distance"
            value={s.distance}
            min={0}
            max={250}
            unit=" px"
            onChange={(distance) => {
              patch(effect, { distance });
            }}
          />
          <Slide
            label={inner ? "Choke" : "Spread"}
            value={s.spread}
            min={0}
            max={100}
            unit="%"
            onChange={(spread) => {
              patch(effect, { spread });
            }}
          />
          <Slide
            label="Size"
            value={s.size}
            min={0}
            max={250}
            unit=" px"
            onChange={(size) => {
              patch(effect, { size });
            }}
          />
          {!inner && (
            <Check
              label="Layer knocks out the drop shadow"
              checked={s.knockout}
              onChange={(knockout) => {
                patch(effect, { knockout });
              }}
            />
          )}
        </Section>
      );
    }
    case "outerGlow":
    case "innerGlow": {
      const g = style[effect];
      if (!g) return null;
      const inner = effect === "innerGlow";
      return (
        <Section title={inner ? "Inner glow" : "Outer glow"}>
          <BlendFields
            blend={g.blend}
            onChange={(blend) => {
              patch(effect, { blend });
            }}
          />
          <ColorField
            label="Colour"
            value={g.color}
            onChange={(color) => {
              patch(effect, { color });
            }}
          />
          <Slide
            label={inner ? "Choke" : "Spread"}
            value={g.spread}
            min={0}
            max={100}
            unit="%"
            onChange={(spread) => {
              patch(effect, { spread });
            }}
          />
          <Slide
            label="Size"
            value={g.size}
            min={0}
            max={250}
            unit=" px"
            onChange={(size) => {
              patch(effect, { size });
            }}
          />
          {inner && (
            <Check
              label="Glow from the middle"
              checked={g.fromCenter}
              onChange={(fromCenter) => {
                patch(effect, { fromCenter });
              }}
            />
          )}
        </Section>
      );
    }
    case "bevel": {
      const b = style.bevel;
      if (!b) return null;
      return (
        <>
          <Section title="Bevel and emboss">
            <Slide
              label="Depth"
              value={b.depth}
              min={1}
              max={1000}
              unit="%"
              onChange={(depth) => {
                patch("bevel", { depth });
              }}
            />
            <Slide
              label="Size"
              value={b.size}
              min={0}
              max={250}
              unit=" px"
              onChange={(size) => {
                patch("bevel", { size });
              }}
            />
            <Slide
              label="Soften"
              value={b.soften}
              min={0}
              max={16}
              unit=" px"
              onChange={(soften) => {
                patch("bevel", { soften });
              }}
            />
            <Slide
              label="Angle"
              value={b.angle}
              min={0}
              max={360}
              unit="°"
              onChange={(angle) => {
                patch("bevel", { angle });
              }}
            />
            <Slide
              label="Altitude"
              value={b.altitude}
              min={0}
              max={90}
              unit="°"
              onChange={(altitude) => {
                patch("bevel", { altitude });
              }}
            />
            <Check
              label="Pressed in instead of raised"
              checked={b.down}
              onChange={(down) => {
                patch("bevel", { down });
              }}
            />
            <Check
              label="Emboss: raise the layer from what is around it"
              checked={b.emboss}
              onChange={(emboss) => {
                patch("bevel", { emboss });
              }}
            />
          </Section>
          <Section title="Highlight">
            <BlendFields
              label="Highlight"
              blend={b.highlight}
              onChange={(highlight) => {
                patch("bevel", { highlight });
              }}
            />
            <ColorField
              label="Colour"
              value={b.highlightColor}
              onChange={(highlightColor) => {
                patch("bevel", { highlightColor });
              }}
            />
          </Section>
          <Section title="Shadow">
            <BlendFields
              label="Shadow"
              blend={b.shadow}
              onChange={(shadow) => {
                patch("bevel", { shadow });
              }}
            />
            <ColorField
              label="Colour"
              value={b.shadowColor}
              onChange={(shadowColor) => {
                patch("bevel", { shadowColor });
              }}
            />
          </Section>
        </>
      );
    }
    case "satin": {
      const s = style.satin;
      if (!s) return null;
      return (
        <Section title="Satin">
          <BlendFields
            blend={s.blend}
            onChange={(blend) => {
              patch("satin", { blend });
            }}
          />
          <ColorField
            label="Colour"
            value={s.color}
            onChange={(color) => {
              patch("satin", { color });
            }}
          />
          <Slide
            label="Angle"
            value={s.angle}
            min={0}
            max={360}
            unit="°"
            onChange={(angle) => {
              patch("satin", { angle });
            }}
          />
          <Slide
            label="Distance"
            value={s.distance}
            min={0}
            max={250}
            unit=" px"
            onChange={(distance) => {
              patch("satin", { distance });
            }}
          />
          <Slide
            label="Size"
            value={s.size}
            min={0}
            max={250}
            unit=" px"
            onChange={(size) => {
              patch("satin", { size });
            }}
          />
          <Check
            label="Invert"
            checked={s.invert}
            onChange={(invert) => {
              patch("satin", { invert });
            }}
          />
        </Section>
      );
    }
    case "colorOverlay": {
      const c = style.colorOverlay;
      if (!c) return null;
      return (
        <Section title="Colour overlay">
          <BlendFields
            blend={c.blend}
            onChange={(blend) => {
              patch("colorOverlay", { blend });
            }}
          />
          <ColorField
            label="Colour"
            value={c.color}
            onChange={(color) => {
              patch("colorOverlay", { color });
            }}
          />
        </Section>
      );
    }
    case "gradientOverlay": {
      const o = style.gradientOverlay;
      if (!o) return null;
      const g = o.gradient;
      const change = (p: Partial<typeof g>) => {
        patch("gradientOverlay", { gradient: { ...g, ...p } });
      };
      return (
        <Section title="Gradient overlay">
          <BlendFields
            blend={o.blend}
            onChange={(blend) => {
              patch("gradientOverlay", { blend });
            }}
          />
          <StyleGradient
            label="Gradient"
            stops={g.stops}
            onChange={(stops) => {
              change({ stops });
            }}
          />
          <div className="flex items-center gap-2">
            <span className="w-20 shrink-0 text-xs">Style</span>
            <select
              aria-label="Gradient style"
              value={g.kind}
              onChange={(e) => {
                change({ kind: e.target.value as GradientKind });
              }}
              className="h-6 min-w-0 flex-1 rounded-md border border-line bg-raised px-1.5 text-xs"
            >
              {KINDS.map(([id, name]) => (
                <option key={id} value={id}>
                  {name}
                </option>
              ))}
            </select>
          </div>
          <Slide
            label="Angle"
            value={g.angle}
            min={-180}
            max={180}
            unit="°"
            onChange={(angle) => {
              change({ angle });
            }}
          />
          <Slide
            label="Scale"
            value={g.scale}
            min={10}
            max={150}
            unit="%"
            onChange={(scale) => {
              change({ scale });
            }}
          />
          <Check
            label="Reverse"
            checked={g.reverse}
            onChange={(reverse) => {
              change({ reverse });
            }}
          />
          <Button
            size="sm"
            tooltip="Fit the gradient to this layer's pixels instead of the whole canvas"
            onClick={() => {
              change(alignGradient(g, layer, canvas));
            }}
          >
            Align with layer
          </Button>
        </Section>
      );
    }
    case "patternOverlay": {
      const o = style.patternOverlay;
      if (!o) return null;
      return (
        <Section title="Pattern overlay">
          <BlendFields
            blend={o.blend}
            onChange={(blend) => {
              patch("patternOverlay", { blend });
            }}
          />
          <div className="flex items-center gap-2">
            <span className="w-20 shrink-0 text-xs">Pattern</span>
            <select
              aria-label="Pattern"
              value={o.pattern.name}
              onChange={(e) => {
                const pattern = patterns.find((p) => p.name === e.target.value);
                if (pattern) patch("patternOverlay", { pattern });
              }}
              className="h-6 min-w-0 flex-1 rounded-md border border-line bg-raised px-1.5 text-xs"
            >
              {patterns.map((p) => (
                <option key={p.name} value={p.name}>
                  {p.name}
                </option>
              ))}
            </select>
          </div>
          <Slide
            label="Scale"
            value={o.scale}
            min={10}
            max={1000}
            unit="%"
            onChange={(scale) => {
              patch("patternOverlay", { scale });
            }}
          />
        </Section>
      );
    }
    case "stroke": {
      const s = style.stroke;
      if (!s) return null;
      return (
        <Section title="Stroke">
          <Slide
            label="Size"
            value={s.size}
            min={1}
            max={250}
            unit=" px"
            onChange={(size) => {
              patch("stroke", { size });
            }}
          />
          <div className="flex items-center gap-2">
            <span className="w-20 shrink-0 text-xs">Position</span>
            <select
              aria-label="Stroke position"
              value={s.position}
              onChange={(e) => {
                patch("stroke", { position: e.target.value as StrokePosition });
              }}
              className="h-6 min-w-0 flex-1 rounded-md border border-line bg-raised px-1.5 text-xs"
            >
              {POSITIONS.map(([id, name]) => (
                <option key={id} value={id}>
                  {name}
                </option>
              ))}
            </select>
          </div>
          <BlendFields
            blend={s.blend}
            onChange={(blend) => {
              patch("stroke", { blend });
            }}
          />
          <ColorField
            label="Colour"
            value={s.color}
            onChange={(color) => {
              patch("stroke", { color });
            }}
          />
        </Section>
      );
    }
  }
}
