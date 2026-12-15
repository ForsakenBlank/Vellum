import type { Bevel } from "../../../bindings/Bevel";
import type { Blend } from "../../../bindings/Blend";
import type { Glow } from "../../../bindings/Glow";
import type { GradientFill } from "../../../bindings/GradientFill";
import type { IRect } from "../../../bindings/IRect";
import type { LayerState } from "../../../bindings/LayerState";
import type { LayerStyle } from "../../../bindings/LayerStyle";
import type { Pattern } from "../../../bindings/Pattern";
import type { Satin } from "../../../bindings/Satin";
import type { Shadow } from "../../../bindings/Shadow";
import type { StrokeEffect } from "../../../bindings/StrokeEffect";

// the layer style dialog's list of effects and the maths on a style that does not need the
// engine: which effects are on, what a new one starts as, and what the badge says.

/** the ten effects, in the order photoshop lists them */
export type EffectKey =
  | "bevel"
  | "stroke"
  | "innerShadow"
  | "innerGlow"
  | "satin"
  | "colorOverlay"
  | "gradientOverlay"
  | "patternOverlay"
  | "outerGlow"
  | "dropShadow";

export const EFFECTS: { key: EffectKey; label: string }[] = [
  { key: "bevel", label: "Bevel and emboss" },
  { key: "stroke", label: "Stroke" },
  { key: "innerShadow", label: "Inner shadow" },
  { key: "innerGlow", label: "Inner glow" },
  { key: "satin", label: "Satin" },
  { key: "colorOverlay", label: "Colour overlay" },
  { key: "gradientOverlay", label: "Gradient overlay" },
  { key: "patternOverlay", label: "Pattern overlay" },
  { key: "outerGlow", label: "Outer glow" },
  { key: "dropShadow", label: "Drop shadow" },
];

export const EMPTY_STYLE: LayerStyle = {
  hidden: false,
  dropShadow: null,
  innerShadow: null,
  outerGlow: null,
  innerGlow: null,
  bevel: null,
  satin: null,
  colorOverlay: null,
  gradientOverlay: null,
  patternOverlay: null,
  stroke: null,
};

const blend = (mode: Blend["mode"], opacity: number): Blend => ({ enabled: true, mode, opacity });

// the starting settings of each effect, the same as the engine's (`styles.rs`) where it
// has them and photoshop's otherwise
const SHADOW: Shadow = {
  blend: blend("multiply", 0.75),
  color: [0, 0, 0, 1],
  angle: 120,
  distance: 5,
  spread: 0,
  size: 5,
  knockout: true,
};

const GLOW: Glow = {
  blend: blend("screen", 0.75),
  color: [1, 1, 0.745, 1],
  spread: 0,
  size: 5,
  fromCenter: false,
};

const BEVEL: Bevel = {
  highlight: blend("screen", 0.75),
  highlightColor: [1, 1, 1, 1],
  shadow: blend("multiply", 0.75),
  shadowColor: [0, 0, 0, 1],
  depth: 100,
  size: 5,
  soften: 0,
  angle: 120,
  altitude: 30,
  down: false,
  emboss: false,
};

const STROKE: StrokeEffect = {
  blend: blend("normal", 1),
  color: [0, 0, 0, 1],
  size: 3,
  position: "outside",
};

const SATIN: Satin = {
  blend: blend("multiply", 0.5),
  color: [0, 0, 0, 1],
  angle: 19,
  distance: 11,
  size: 14,
  invert: true,
};

export const GRADIENT: GradientFill = {
  kind: "linear",
  stops: [
    { at: 0, color: [0, 0, 0, 1] },
    { at: 1, color: [1, 1, 1, 1] },
  ],
  angle: 90,
  scale: 100,
  reverse: false,
  offset: [0, 0],
};

/** a new effect with its starting settings. the pattern overlay needs a pattern to start
 * from, so it is null until the catalogue has one. */
export function newEffect(key: EffectKey, patterns: readonly Pattern[]): LayerStyle[EffectKey] {
  switch (key) {
    case "bevel":
      return structuredClone(BEVEL);
    case "stroke":
      return structuredClone(STROKE);
    case "innerShadow":
    case "dropShadow":
      return structuredClone(SHADOW);
    case "innerGlow":
    case "outerGlow":
      return structuredClone(GLOW);
    case "satin":
      return structuredClone(SATIN);
    case "colorOverlay":
      return { blend: blend("normal", 1), color: [1, 0, 0, 1] };
    case "gradientOverlay":
      return { blend: blend("normal", 1), gradient: structuredClone(GRADIENT) };
    case "patternOverlay": {
      const pattern = patterns[0];
      return pattern ? { blend: blend("normal", 1), pattern, scale: 100 } : null;
    }
  }
}

/** the blend settings every effect has, bevel's two being its highlight and shadow */
function blendsOf(style: LayerStyle, key: EffectKey): Blend[] {
  switch (key) {
    case "bevel":
      return style.bevel ? [style.bevel.highlight, style.bevel.shadow] : [];
    case "stroke":
    case "innerShadow":
    case "innerGlow":
    case "satin":
    case "colorOverlay":
    case "gradientOverlay":
    case "patternOverlay":
    case "outerGlow":
    case "dropShadow": {
      const effect = style[key];
      return effect ? [effect.blend] : [];
    }
  }
}

/** whether an effect is ticked. an effect can be stored but switched off. */
export function isOn(style: LayerStyle, key: EffectKey): boolean {
  return blendsOf(style, key).some((b) => b.enabled);
}

/** whether an effect would draw: ticked, and not faded to nothing */
function draws(style: LayerStyle, key: EffectKey): boolean {
  return blendsOf(style, key).some((b) => b.enabled && b.opacity > 0);
}

/** true when the style would change how the layer looks, like the engine's `shows` */
export function styleShows(style: LayerStyle | null | undefined): boolean {
  if (!style || style.hidden) return false;
  return EFFECTS.some((e) => {
    if (e.key === "bevel") return isOn(style, "bevel");
    return draws(style, e.key);
  });
}

/** the style has nothing stored at all, so the engine would drop it */
export function isEmpty(style: LayerStyle): boolean {
  return EFFECTS.every((e) => style[e.key] === null);
}

/** ticks or unticks an effect, starting it with its default settings the first time */
export function setOn(
  style: LayerStyle,
  key: EffectKey,
  on: boolean,
  patterns: readonly Pattern[],
): LayerStyle {
  const current = style[key];
  if (current === null) {
    if (!on) return style;
    return { ...style, [key]: newEffect(key, patterns) };
  }
  if (key === "bevel") {
    const bevel = style.bevel;
    if (!bevel) return style;
    return {
      ...style,
      bevel: {
        ...bevel,
        highlight: { ...bevel.highlight, enabled: on },
        shadow: { ...bevel.shadow, enabled: on },
      },
    };
  }
  const effect = style[key];
  if (!effect) return style;
  return { ...style, [key]: { ...effect, blend: { ...effect.blend, enabled: on } } };
}

/** changes some settings of one effect */
export function patchEffect<K extends EffectKey>(
  style: LayerStyle,
  key: K,
  patch: Partial<NonNullable<LayerStyle[K]>>,
): LayerStyle {
  const current = style[key];
  if (!current) return style;
  return { ...style, [key]: { ...current, ...patch } };
}

/** the effects that are ticked, in the dialog's order, for the badge and its tooltip */
export function activeEffects(style: LayerStyle | null | undefined): string[] {
  if (!style) return [];
  return EFFECTS.filter((e) => isOn(style, e.key)).map((e) => e.label);
}

/** what the layers panel's fx badge says: the effects, or that they are hidden */
export function badgeText(style: LayerStyle | null | undefined): string {
  const names = activeEffects(style);
  if (names.length === 0) return "No effects are switched on.";
  const list = names.join(", ");
  return style?.hidden ? `${list} (hidden)` : list;
}

/** a style from the engine or a saved preset, with anything an older file lacked filled in */
export function normalizeStyle(raw: Partial<LayerStyle> | null | undefined): LayerStyle {
  return { ...EMPTY_STYLE, ...(raw ?? {}) };
}

/** gradient overlays span the canvas, so this moves and scales one to span a layer's own
 * box instead, the way photoshop's "align with layer" does */
export function alignGradient(
  gradient: GradientFill,
  layer: IRect,
  canvas: { width: number; height: number },
): GradientFill {
  if (layer.w <= 0 || layer.h <= 0) return gradient;
  const rad = (gradient.angle * Math.PI) / 180;
  const c = Math.abs(Math.cos(rad));
  const s = Math.abs(Math.sin(rad));
  const k =
    gradient.kind === "linear"
      ? (layer.w * c + layer.h * s) / Math.max(canvas.width * c + canvas.height * s, 1e-6)
      : Math.hypot(layer.w, layer.h) / Math.max(Math.hypot(canvas.width, canvas.height), 1e-6);
  return {
    ...gradient,
    scale: Math.max(1, Math.round(k * 1000) / 10),
    offset: [layer.x + layer.w / 2 - canvas.width / 2, layer.y + layer.h / 2 - canvas.height / 2],
  };
}

/** true when two styles have the same settings, so ok with nothing changed adds no step */
export function sameStyle(a: LayerStyle, b: LayerStyle): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

/** true for layers that can carry a style: not groups, not adjustment layers */
export function canStyle(layer: LayerState): boolean {
  return !layer.group && layer.adjustment === null;
}
