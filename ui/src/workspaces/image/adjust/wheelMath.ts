// colour grading wheels: the angle is the hue (0 at the top, turning clockwise like the
// colours around the wheel) and the distance from the middle is the saturation.

export interface Wheel {
  hue: number;
  saturation: number;
}

/** where a hue and saturation sit in a wheel with this radius, from its centre */
export function wheelPoint(hue: number, saturation: number, radius: number): [number, number] {
  const angle = (hue * Math.PI) / 180;
  const distance = (Math.min(100, Math.max(0, saturation)) / 100) * radius;
  return [Math.sin(angle) * distance, -Math.cos(angle) * distance];
}

/** the hue and saturation for a point `dx`, `dy` from the centre of a wheel */
export function wheelFromPoint(dx: number, dy: number, radius: number): Wheel {
  const degrees = (Math.atan2(dx, -dy) * 180) / Math.PI;
  const distance = Math.hypot(dx, dy);
  return {
    hue: Math.round(((degrees % 360) + 360) % 360),
    saturation: Math.round(Math.min(1, distance / Math.max(radius, 1e-6)) * 100),
  };
}
