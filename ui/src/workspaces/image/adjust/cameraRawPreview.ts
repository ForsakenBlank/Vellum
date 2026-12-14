import type { FilterPreview } from "../../../bindings/FilterPreview";
import type { Params } from "./controls";

export type CameraRawView = "after" | "before" | "split";

/** the filter the canvas should show for the dialog's settings, or none for the before view */
export function previewFor(
  layer: number,
  params: Params,
  view: CameraRawView,
  split: number,
): FilterPreview | null {
  if (view === "before") return null;
  return {
    layer,
    kind: "effect.camera_raw",
    params,
    split: view === "split" ? Math.min(1, Math.max(0, split)) : null,
    replace: null,
  };
}
