import type { LayerState } from "../../../bindings/LayerState";

/** liquify and puppet warp bend a layer's own pixels, so the layer must have some: not a
 * group, adjustment, fill, smart object, text or shape layer */
export function canWarp(layer: LayerState | undefined): boolean {
  if (!layer) return false;
  return !(
    layer.group ||
    layer.adjustment ||
    layer.fillLayer ||
    layer.smart ||
    layer.text ||
    layer.shape
  );
}
