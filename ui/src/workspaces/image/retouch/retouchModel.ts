import type { BrushSettings } from "../../../bindings/BrushSettings";
import type { BrushTool } from "../../../bindings/BrushTool";
import type { BlurKind, HealKind, ToneKind, ToolId, ToolState } from "../store";

// what the retouching tools are and what each one asks the engine for. kept free of the
// window so the tool settings can be tested on their own.

export type RetouchKind =
  | "clone"
  | "spot"
  | "heal"
  | "patch"
  | "move"
  | "redEye"
  | "dodge"
  | "burn"
  | "sponge"
  | "blur"
  | "sharpen"
  | "smudge";

/** the order shift J, shift O and the options bar go through each group */
export const HEAL_KINDS: readonly HealKind[] = ["spot", "heal", "patch", "move", "redEye"];
export const TONE_KINDS: readonly ToneKind[] = ["dodge", "burn", "sponge"];
export const BLUR_KINDS: readonly BlurKind[] = ["blur", "sharpen", "smudge"];

export const RETOUCH_TOOLS: readonly ToolId[] = ["clone", "heal", "tone", "blur"];

export function isRetouchTool(tool: ToolId): boolean {
  return RETOUCH_TOOLS.includes(tool);
}

/** which retouching tool is picked, or null when the current tool is something else */
export function retouchKind(t: Pick<ToolState, "tool" | "healKind" | "toneKind" | "blurKind">) {
  switch (t.tool) {
    case "clone":
      return "clone";
    case "heal":
      return t.healKind;
    case "tone":
      return t.toneKind;
    case "blur":
      return t.blurKind;
    default:
      return null;
  }
}

const BRUSH_TOOL: Partial<Record<RetouchKind, BrushTool>> = {
  clone: "cloneStamp",
  spot: "spotHealing",
  heal: "healing",
  dodge: "dodge",
  burn: "burn",
  sponge: "sponge",
  blur: "blur",
  sharpen: "sharpen",
  smudge: "smudge",
};

/** the engine's brush for a tool, or null for the tools that work on a selection */
export function brushToolFor(kind: RetouchKind): BrushTool | null {
  return BRUSH_TOOL[kind] ?? null;
}

/** clone stamp and the healing brush copy from somewhere, so they need a source point */
export function needsSource(kind: RetouchKind): boolean {
  return kind === "clone" || kind === "heal";
}

/** tools that work on the selection or a box rather than painting */
export function usesSelection(kind: RetouchKind): boolean {
  return kind === "patch" || kind === "move" || kind === "redEye";
}

export const RETOUCH_TITLES: Record<RetouchKind, string> = {
  clone: "Clone stamp",
  spot: "Spot healing brush",
  heal: "Healing brush",
  patch: "Patch",
  move: "Content-aware move",
  redEye: "Red eye",
  dodge: "Dodge",
  burn: "Burn",
  sponge: "Sponge",
  blur: "Blur",
  sharpen: "Sharpen",
  smudge: "Smudge",
};

/** one line saying what the tool does and how to start, for the options bar */
export const RETOUCH_HINTS: Record<RetouchKind, string> = {
  clone: "Alt click to pick where to copy from, then paint",
  spot: "Paint over a blemish and it heals from what is around it",
  heal: "Alt click to pick where to copy from, then paint",
  patch: "Draw around a flaw, then drag the selection onto clean skin",
  move: "Draw around something, then drag it to where it should be",
  redEye: "Drag a box around the eyes, or click one",
  dodge: "Paint to lighten",
  burn: "Paint to darken",
  sponge: "Paint to make colours richer or duller",
  blur: "Paint to soften",
  sharpen: "Paint to crisp up",
  smudge: "Drag to smear colour along the stroke",
};

/** what to send the engine to start a stroke with this tool */
export function strokeSettings(
  kind: RetouchKind,
  base: BrushSettings,
  extra: {
    offset: [number, number];
    foreground: [number, number, number];
    background: [number, number, number];
    seed: number;
  },
): BrushSettings | null {
  const tool = brushToolFor(kind);
  if (!tool) return null;
  return {
    ...base,
    tool,
    color: extra.foreground,
    background: extra.background,
    seed: extra.seed,
    retouch: { ...base.retouch, offset: extra.offset },
  };
}

/** a click in the red eye tool without a drag makes a box this big, in pixels */
export const RED_EYE_CLICK_SIZE = 64;

export interface BoxPx {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** the box the red eye tool works inside: the dragged corners, or a square round a click */
export function redEyeBox(
  a: readonly [number, number],
  b: readonly [number, number],
  canvas: { width: number; height: number },
): BoxPx | null {
  let x0 = Math.min(a[0], b[0]);
  let y0 = Math.min(a[1], b[1]);
  let x1 = Math.max(a[0], b[0]);
  let y1 = Math.max(a[1], b[1]);
  if (x1 - x0 < 3 && y1 - y0 < 3) {
    const half = RED_EYE_CLICK_SIZE / 2;
    x0 = a[0] - half;
    y0 = a[1] - half;
    x1 = a[0] + half;
    y1 = a[1] + half;
  }
  x0 = Math.max(0, Math.floor(x0));
  y0 = Math.max(0, Math.floor(y0));
  x1 = Math.min(canvas.width, Math.ceil(x1));
  y1 = Math.min(canvas.height, Math.ceil(y1));
  if (x1 <= x0 || y1 <= y0) return null;
  return { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
}

/** true when (x, y) is inside a polygon loop, for telling a drag on the selection from a new one */
export function insideLoops(
  loops: readonly (readonly (readonly [number, number])[])[],
  x: number,
  y: number,
) {
  let inside = false;
  for (const loop of loops) {
    for (let i = 0, j = loop.length - 1; i < loop.length; j = i++) {
      const a = loop[i];
      const b = loop[j];
      if (!a || !b) continue;
      if (a[1] > y !== b[1] > y && x < ((b[0] - a[0]) * (y - a[1])) / (b[1] - a[1]) + a[0]) {
        inside = !inside;
      }
    }
  }
  return inside;
}
