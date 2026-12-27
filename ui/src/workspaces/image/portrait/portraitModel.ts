import type { LayerState } from "../../../bindings/LayerState";
import type { SmartFilter } from "../../../bindings/SmartFilter";

/** the render node behind portrait blur */
export const DEPTH_BLUR = "effect.depth_blur";

/** a layer's portrait blur, if it has one */
export function blurOf(layer: LayerState): SmartFilter | undefined {
  return layer.smart?.filters.find((f) => f.kind === DEPTH_BLUR);
}

export function numberOf(filter: SmartFilter, key: string, fallback: number): number {
  const found = filter.params[key];
  return found?.type === "float" || found?.type === "int" ? found.value : fallback;
}

export function pointOf(filter: SmartFilter): [number, number] | null {
  const found = filter.params.point;
  return found?.type === "point" ? found.value : null;
}
