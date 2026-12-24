import type { UpscaleModel } from "../../../bindings/UpscaleModel";

/** the most pixels rust makes, see crates/vellum-image/src/upscale.rs */
export const MOST_PIXELS = 400_000_000;

export const SIZES: { value: "2" | "4"; label: string; tooltip: string }[] = [
  { value: "2", label: "2x", tooltip: "Twice as wide and twice as high" },
  { value: "4", label: "4x", tooltip: "Four times as wide and four times as high" },
];

export const MODELS: { value: UpscaleModel; label: string; tooltip: string }[] = [
  { value: "fast", label: "Faster", tooltip: "Clean and quick, with softer textures" },
  { value: "best", label: "Best detail", tooltip: "Draws the finest detail. Much slower" },
];

export interface Bigger {
  width: number;
  height: number;
  megapixels: number;
  /** more than vellum can hold */
  tooBig: boolean;
}

export function biggerBy(width: number, height: number, by: number): Bigger {
  const [w, h] = [width * by, height * by];
  return { width: w, height: h, megapixels: (w * h) / 1e6, tooBig: w * h > MOST_PIXELS };
}

/** what to say about how long it takes, when that is worth saying */
export function patience(model: UpscaleModel, onProcessor: boolean): string | null {
  if (!onProcessor || model !== "best") return null;
  return "This computer runs AI on its processor, where Best detail takes several minutes for each megapixel. Faster takes seconds.";
}
