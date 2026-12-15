import type { LiquifyBrush } from "../../../bindings/LiquifyBrush";
import type { LiquifyTool } from "../../../bindings/LiquifyTool";

// the liquify dialog's tools and what they send the engine

export interface LiquifyOptions {
  tool: LiquifyTool;
  /** diameter in document pixels */
  size: number;
  /** 0 to 1: how soft the brush edge is */
  density: number;
  /** 0 to 1: how much each step moves */
  pressure: number;
  /** 0 to 1: how fast a held brush keeps working */
  rate: number;
  /** a pen's pressure scales the brush pressure */
  penPressure: boolean;
}

export const defaultLiquify: LiquifyOptions = {
  tool: "forwardWarp",
  size: 120,
  density: 0.5,
  pressure: 0.5,
  rate: 0.5,
  penPressure: true,
};

export interface LiquifyToolInfo {
  id: LiquifyTool;
  label: string;
  key: string;
  tip: string;
}

export const LIQUIFY_TOOLS: readonly LiquifyToolInfo[] = [
  { id: "forwardWarp", label: "Forward warp", key: "W", tip: "Push pixels along as you drag" },
  {
    id: "twirl",
    label: "Twirl",
    key: "C",
    tip: "Turn pixels clockwise. Hold still to keep turning",
  },
  { id: "pucker", label: "Pucker", key: "S", tip: "Pull pixels in to the middle of the brush" },
  { id: "bloat", label: "Bloat", key: "B", tip: "Push pixels out from the middle of the brush" },
  { id: "smooth", label: "Smooth", key: "E", tip: "Even out sharp bends" },
  {
    id: "reconstruct",
    label: "Reconstruct",
    key: "R",
    tip: "Paint the picture back to how it was",
  },
  { id: "freeze", label: "Freeze mask", key: "F", tip: "Paint over what must not move" },
  { id: "thaw", label: "Thaw mask", key: "D", tip: "Rub the freeze mask out" },
];

/** the tool a key picks, for the keys photoshop's liquify uses */
export function toolForKey(key: string): LiquifyTool | null {
  const k = key.toUpperCase();
  return LIQUIFY_TOOLS.find((t) => t.key === k)?.id ?? null;
}

/** tools that keep working while the brush is held still */
export function holdsStill(tool: LiquifyTool): boolean {
  return tool !== "forwardWarp" && tool !== "freeze" && tool !== "thaw";
}

export function paintsMask(tool: LiquifyTool): boolean {
  return tool === "freeze" || tool === "thaw";
}

/** what to send the engine. a pen's pressure (0 to 1) scales the brush pressure. */
export function brushFor(o: LiquifyOptions, penPressure = 1): LiquifyBrush {
  const scale = o.penPressure ? Math.min(1, Math.max(0.05, penPressure)) : 1;
  return {
    tool: o.tool,
    size: o.size,
    density: o.density,
    pressure: Math.min(1, Math.max(0, o.pressure * scale)),
  };
}

/** how long a held brush waits between steps, in milliseconds. a higher rate is quicker. */
export function holdInterval(rate: number): number {
  return Math.round(160 - Math.min(1, Math.max(0, rate)) * 140);
}

/**
 * the points from one pointer position to the next, no further apart than `step`. fast
 * mouse moves skip over pixels, and the brush works where it lands, so a long jump would
 * leave gaps. the first point (where the brush was) is left out.
 */
export function densify(
  from: readonly [number, number],
  to: readonly [number, number],
  step: number,
): [number, number][] {
  const dx = to[0] - from[0];
  const dy = to[1] - from[1];
  const length = Math.hypot(dx, dy);
  const n = Math.max(1, Math.ceil(length / Math.max(1, step)));
  const out: [number, number][] = [];
  for (let i = 1; i <= n; i++) out.push([from[0] + (dx * i) / n, from[1] + (dy * i) / n]);
  return out;
}

/** the brush that rubs out the whole freeze mask when dabbed anywhere */
export const THAW_ALL: LiquifyBrush = { tool: "thaw", size: 1e6, pressure: 1, density: 0 };

export function stepSize(size: number, direction: 1 | -1): number {
  const next = direction > 0 ? size * 1.15 + 2 : size / 1.15 - 2;
  return Math.round(Math.min(2000, Math.max(1, next)));
}
