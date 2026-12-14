// the maths behind the levels editor. the engine's levels node maps
// out = outBlack + pow((in - black) / (white - black), 1 / gamma) * (outWhite - outBlack),
// so the input that comes out as 50 percent grey sits at 0.5 ^ gamma of the way from the
// black point to the white point. photoshop shows that spot as the midtone slider.

export interface Levels {
  inputBlack: number;
  inputWhite: number;
  gamma: number;
  outputBlack: number;
  outputWhite: number;
}

export const defaultLevels: Levels = {
  inputBlack: 0,
  inputWhite: 255,
  gamma: 1,
  outputBlack: 0,
  outputWhite: 255,
};

export const GAMMA_MIN = 0.01;
export const GAMMA_MAX = 9.99;

const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

/** where the midtone slider sits between the black and white points, 0 to 1 */
export function gammaToPosition(gamma: number): number {
  return Math.pow(0.5, clamp(gamma, GAMMA_MIN, GAMMA_MAX));
}

/** the gamma for a midtone slider position between the black and white points */
export function positionToGamma(position: number): number {
  const p = clamp(position, 0.001, 0.999);
  return clamp(Math.log(p) / Math.log(0.5), GAMMA_MIN, GAMMA_MAX);
}

/** a gamma in the form the field shows, two decimals */
export function roundGamma(gamma: number): number {
  return Number(clamp(gamma, GAMMA_MIN, GAMMA_MAX).toFixed(2));
}

/** the black point, kept at least one level under the white point */
export function setInputBlack(l: Levels, value: number): Levels {
  return { ...l, inputBlack: clamp(Math.round(value), 0, l.inputWhite - 1) };
}

export function setInputWhite(l: Levels, value: number): Levels {
  return { ...l, inputWhite: clamp(Math.round(value), l.inputBlack + 1, 255) };
}

/** moves the midtone slider to an input level between the two points */
export function setMidtoneAt(l: Levels, level: number): Levels {
  const span = Math.max(l.inputWhite - l.inputBlack, 1);
  return { ...l, gamma: roundGamma(positionToGamma((level - l.inputBlack) / span)) };
}

/** the input level the midtone slider sits at */
export function midtoneLevel(l: Levels): number {
  return l.inputBlack + (l.inputWhite - l.inputBlack) * gammaToPosition(l.gamma);
}

export function setOutputBlack(l: Levels, value: number): Levels {
  return { ...l, outputBlack: clamp(Math.round(value), 0, 255) };
}

export function setOutputWhite(l: Levels, value: number): Levels {
  return { ...l, outputWhite: clamp(Math.round(value), 0, 255) };
}

/** the levels' result for an input from 0 to 1, like the engine, for drawing the preview */
export function applyLevels(l: Levels, x: number): number {
  const span = Math.max(l.inputWhite - l.inputBlack, 1e-6) / 255;
  const v = Math.min(1, Math.max(0, (x - l.inputBlack / 255) / span));
  const shaped = Math.pow(v, 1 / clamp(l.gamma, GAMMA_MIN, GAMMA_MAX));
  return l.outputBlack / 255 + shaped * ((l.outputWhite - l.outputBlack) / 255);
}

/** black and white points that clip `share` of the pixels at each end, like the Auto button */
export function autoLevels(counts: readonly number[], share = 0.001): Levels {
  const total = counts.reduce((a, b) => a + b, 0);
  if (total === 0) return defaultLevels;
  const limit = total * share;
  let low = 0;
  let sum = 0;
  for (let i = 0; i < counts.length; i++) {
    sum += counts[i] ?? 0;
    if (sum > limit) {
      low = i;
      break;
    }
  }
  let high = counts.length - 1;
  sum = 0;
  for (let i = counts.length - 1; i >= 0; i--) {
    sum += counts[i] ?? 0;
    if (sum > limit) {
      high = i;
      break;
    }
  }
  if (high <= low) return defaultLevels;
  return { ...defaultLevels, inputBlack: low, inputWhite: high };
}
