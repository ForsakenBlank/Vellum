import type { GradientStop } from "../../../bindings/GradientStop";
import { toHex } from "../geometry";

// colour stop edits for the gradient editor. stops stay sorted by offset.

const clamp01 = (v: number) => Math.min(1, Math.max(0, v));

export interface Edited {
  stops: GradientStop[];
  index: number;
}

const byOffset = (a: GradientStop, b: GradientStop) => a.offset - b.offset;

/** the colour the gradient has at an offset, mixing the two stops around it */
export function colorAt(
  stops: readonly GradientStop[],
  offset: number,
): [number, number, number, number] {
  const sorted = [...stops].sort(byOffset);
  const first = sorted[0];
  const last = sorted[sorted.length - 1];
  if (!first || !last) return [0, 0, 0, 1];
  if (offset <= first.offset) return first.color;
  if (offset >= last.offset) return last.color;
  for (let i = 0; i < sorted.length - 1; i++) {
    const a = sorted[i];
    const b = sorted[i + 1];
    if (a && b && offset >= a.offset && offset <= b.offset) {
      const t = (offset - a.offset) / Math.max(b.offset - a.offset, 1e-6);
      return a.color.map((c, k) => c + ((b.color[k] ?? c) - c) * t) as [
        number,
        number,
        number,
        number,
      ];
    }
  }
  return last.color;
}

/** adds a stop with the gradient's own colour there. without an offset it goes in the
 * middle of the widest gap. */
export function addStop(stops: readonly GradientStop[], offset: number | undefined): Edited {
  const sorted = [...stops].sort(byOffset);
  let at = offset;
  if (at === undefined) {
    let widest = -1;
    at = 0.5;
    for (let i = 0; i < sorted.length - 1; i++) {
      const a = sorted[i];
      const b = sorted[i + 1];
      if (a && b && b.offset - a.offset > widest) {
        widest = b.offset - a.offset;
        at = (a.offset + b.offset) / 2;
      }
    }
  }
  const stop: GradientStop = { offset: clamp01(at), color: colorAt(sorted, clamp01(at)) };
  const out = [...sorted, stop].sort(byOffset);
  return { stops: out, index: out.indexOf(stop) };
}

/** moves a stop. it may pass others, and the list is sorted again. */
export function moveStop(stops: readonly GradientStop[], index: number, offset: number): Edited {
  const moved = stops[index];
  if (!moved) return { stops: [...stops], index };
  const next = { ...moved, offset: clamp01(offset) };
  const out = stops.map((s, i) => (i === index ? next : s)).sort(byOffset);
  return { stops: out, index: out.indexOf(next) };
}

/** takes a stop away. a gradient keeps at least two. */
export function removeStop(stops: readonly GradientStop[], index: number): GradientStop[] {
  return stops.length <= 2 ? [...stops] : stops.filter((_, i) => i !== index);
}

/** a css gradient for the stops */
export function gradientCss(stops: readonly GradientStop[]): string {
  const list = [...stops]
    .sort(byOffset)
    .map((s) => `${toHex(s.color)} ${(s.offset * 100).toFixed(1)}%`);
  return `linear-gradient(to right, ${list.join(", ")})`;
}
