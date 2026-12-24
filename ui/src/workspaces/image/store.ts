import { create } from "zustand";

import type { BrushSettings } from "../../bindings/BrushSettings";
import type { Combine } from "../../bindings/Combine";
import type { FillSettings } from "../../bindings/FillSettings";
import type { GradientKind } from "../../bindings/GradientKind";
import type { PathOp } from "../../bindings/PathOp";
import type { StrokeAlign } from "../../bindings/StrokeAlign";
import { type TypeStyle, defaultTypeStyle } from "./text/textModel";
import type { ShapeKind } from "./vector/shapeGeometry";

// the image editor's tools and their options. this is per window and only a convenience,
// like the palette's recent commands, so it is remembered in local storage rather than
// in rust: nothing here is part of a document.

export type ToolId =
  | "move"
  | "marquee"
  | "lasso"
  | "wand"
  | "smart"
  | "remove"
  | "eyedropper"
  | "brush"
  | "eraser"
  | "gradient"
  | "crop"
  | "clone"
  | "heal"
  | "tone"
  | "blur"
  | "text"
  | "shape"
  | "pen"
  | "pathSelect"
  | "artboard"
  | "hand"
  | "zoom";

export type MarqueeShape = "rect" | "ellipse";
export type LassoKind = "free" | "polygon" | "magnetic";
export type WandKind = "wand" | "quick";
export type BrushKind = "brush" | "pencil";
export type FillKind = "gradient" | "bucket";
export type CropKind = "crop" | "perspective";
/** the healing group's tools, in the order shift J goes through them */
export type HealKind = "spot" | "heal" | "patch" | "move" | "redEye";
export type ToneKind = "dodge" | "burn" | "sponge";
export type BlurKind = "blur" | "sharpen" | "smudge";
/** patch heals the selection from where it is dragged to, or copies it there and heals it */
export type PatchMode = "source" | "destination";
export type MoveMode = "move" | "extend";

export type Rgb = [number, number, number];
export type Rgba = [number, number, number, number];

export type DashStyle = "solid" | "dashed" | "dotted";
/** a shape tool draws a shape layer, or adds to the current path */
export type ShapeMode = "shape" | "path";
export type PenKind = "pen" | "curvature";
export type PathSelectKind = "path" | "direct";

/** what the shape tools draw, and how new shapes are filled and stroked */
export interface ShapeOptions {
  kind: ShapeKind;
  mode: ShapeMode;
  fill: Rgba | null;
  stroke: Rgba | null;
  strokeWidth: number;
  dash: DashStyle;
  align: StrokeAlign;
  /** how a new shape meets the current shape layer: "new" makes a layer of its own */
  op: "new" | PathOp;
  radius: number;
  sides: number;
  star: boolean;
  /** the star's inner radius as a share of the outer, 0.05 to 0.95 */
  inset: number;
  weight: number;
  arrowStart: boolean;
  arrowEnd: boolean;
  custom: string;
}

export const defaultShape: ShapeOptions = {
  kind: "rect",
  mode: "shape",
  fill: [0.2, 0.45, 0.9, 1],
  stroke: null,
  strokeWidth: 4,
  dash: "solid",
  align: "center",
  op: "new",
  radius: 0,
  sides: 5,
  star: false,
  inset: 0.5,
  weight: 4,
  arrowStart: false,
  arrowEnd: false,
  custom: "Heart",
};

export interface ToolState {
  tool: ToolId;
  marquee: MarqueeShape;
  lasso: LassoKind;
  wand: WandKind;
  brushKind: BrushKind;
  fill: FillKind;
  cropKind: CropKind;
  healKind: HealKind;
  toneKind: ToneKind;
  blurKind: BlurKind;
  brush: BrushSettings;
  eraser: BrushSettings;
  /** shared by clone stamp, the healing brushes, dodge, burn, sponge, blur, sharpen, smudge
   * and the object remover */
  retouchBrush: BrushSettings;
  /** the object remover starts after each stroke, instead of waiting for the button */
  removeAtOnce: boolean;
  /** clone and healing keep the same offset between strokes, like photoshop's aligned */
  aligned: boolean;
  /** draw the source footprint and a line to it while cloning and healing */
  cloneOverlay: boolean;
  patchMode: PatchMode;
  moveMode: MoveMode;
  /** red eye: how much of the red area counts as pupil, and how dark it goes, 0 to 1 */
  pupil: number;
  darken: number;
  selectMode: Combine;
  /** what a plain click of smart select does. it adds, since picking one thing after
   * another is what the tool is for. */
  smartMode: Combine;
  feather: number;
  antiAlias: boolean;
  tolerance: number;
  contiguous: boolean;
  sampleAll: boolean;
  quickSize: number;
  magneticWidth: number;
  magneticContrast: number;
  gradientKind: GradientKind;
  gradientReverse: boolean;
  gradientDither: boolean;
  gradientOpacity: number;
  /** the gradient fades the foreground out to nothing instead of to the background */
  gradientToClear: boolean;
  bucket: Omit<FillSettings, "color">;
  sampleSize: number;
  sampleLayers: "current" | "all";
  foreground: Rgb;
  background: Rgb;
  /** what new text starts with */
  typeStyle: TypeStyle;
  shape: ShapeOptions;
  penKind: PenKind;
  /** the pen's new anchors join on the curve where the pointer passes, and clicking an
   * anchor deletes it, like photoshop's auto add and delete */
  autoAddDelete: boolean;
  pathSelect: PathSelectKind;
  /** the background a new artboard starts with, none for see through */
  artboardBackground: Rgba | null;
}

export const defaultBrush: BrushSettings = {
  tool: "brush",
  size: 30,
  hardness: 0.8,
  opacity: 1,
  flow: 1,
  spacing: 0.1,
  smoothing: 0.1,
  scatter: 0,
  count: 1,
  angle: 0,
  roundness: 1,
  textureDepth: 0,
  textureScale: 100,
  pressureSize: true,
  pressureOpacity: false,
  pressureFlow: false,
  minSize: 0,
  tilt: false,
  mode: "normal",
  color: [0, 0, 0],
  background: [1, 1, 1],
  seed: 1,
  retouch: {
    offset: [0, 0],
    sampleAll: false,
    range: "midtones",
    exposure: 0.5,
    desaturate: false,
    strength: 0.5,
    fingerPainting: false,
  },
};

export const defaultRetouchBrush: BrushSettings = {
  ...defaultBrush,
  size: 40,
  hardness: 0.5,
  // retouching reads the pixels under the dab, so one stroke should not pile up on itself
  spacing: 0.15,
  smoothing: 0,
  retouch: { ...defaultBrush.retouch },
};

export const defaultTools: ToolState = {
  tool: "brush",
  marquee: "rect",
  lasso: "free",
  wand: "wand",
  brushKind: "brush",
  fill: "gradient",
  cropKind: "crop",
  healKind: "heal",
  toneKind: "dodge",
  blurKind: "blur",
  brush: defaultBrush,
  eraser: { ...defaultBrush, tool: "eraser", hardness: 0.5, size: 40 },
  retouchBrush: defaultRetouchBrush,
  removeAtOnce: true,
  aligned: true,
  cloneOverlay: true,
  patchMode: "source",
  moveMode: "move",
  pupil: 0.5,
  darken: 0.5,
  selectMode: "replace",
  smartMode: "add",
  feather: 0,
  antiAlias: true,
  tolerance: 32,
  contiguous: true,
  sampleAll: false,
  quickSize: 20,
  magneticWidth: 10,
  magneticContrast: 0.3,
  gradientKind: "linear",
  gradientReverse: false,
  gradientDither: true,
  gradientOpacity: 1,
  gradientToClear: false,
  bucket: {
    tolerance: 32,
    contiguous: true,
    antiAlias: true,
    sampleAll: false,
    opacity: 1,
    mode: "normal",
  },
  sampleSize: 1,
  sampleLayers: "all",
  foreground: [0, 0, 0],
  background: [1, 1, 1],
  typeStyle: defaultTypeStyle,
  shape: defaultShape,
  penKind: "pen",
  autoAddDelete: true,
  pathSelect: "path",
  artboardBackground: [1, 1, 1, 1],
};

const KEY = "vellum.imageTools";

function load(): ToolState {
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(KEY) ?? "null");
    if (raw && typeof raw === "object") {
      const saved = raw as Partial<ToolState>;
      return {
        ...defaultTools,
        ...saved,
        brush: { ...defaultTools.brush, ...saved.brush },
        eraser: { ...defaultTools.eraser, ...saved.eraser },
        retouchBrush: {
          ...defaultTools.retouchBrush,
          ...saved.retouchBrush,
          retouch: { ...defaultTools.retouchBrush.retouch, ...saved.retouchBrush?.retouch },
        },
        bucket: { ...defaultTools.bucket, ...saved.bucket },
        shape: { ...defaultTools.shape, ...saved.shape },
        typeStyle: {
          ...defaultTools.typeStyle,
          ...saved.typeStyle,
          paragraph: { ...defaultTools.typeStyle.paragraph, ...saved.typeStyle?.paragraph },
        },
      };
    }
  } catch {
    // storage can be blocked or hold something old; the defaults are fine
  }
  return defaultTools;
}

const RETOUCH_BRUSH: readonly ToolId[] = ["clone", "heal", "tone", "blur", "remove"];

/** the brush settings the size and hardness shortcuts change for this tool */
export function brushOf(s: ToolState): BrushSettings {
  return s.tool === "eraser" ? s.eraser : RETOUCH_BRUSH.includes(s.tool) ? s.retouchBrush : s.brush;
}

interface Store extends ToolState {
  set: (patch: Partial<ToolState>) => void;
  setBrush: (patch: Partial<BrushSettings>) => void;
}

export const useImageTools = create<Store>()((set) => ({
  ...load(),
  set: (patch) => {
    set(patch);
  },
  setBrush: (patch) => {
    set((s) => {
      const key =
        s.tool === "eraser" ? "eraser" : brushOf(s) === s.retouchBrush ? "retouchBrush" : "brush";
      return { [key]: { ...s[key], ...patch } };
    });
  },
}));

useImageTools.subscribe((state) => {
  try {
    // json leaves the store's functions out by itself
    localStorage.setItem(KEY, JSON.stringify(state));
  } catch {
    // the options are only a convenience
  }
});
