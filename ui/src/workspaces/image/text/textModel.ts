import type { ImageState } from "../../../bindings/ImageState";
import type { LayerState } from "../../../bindings/LayerState";
import type { SubPath } from "../../../bindings/SubPath";
import type { TextLayer } from "../../../bindings/TextLayer";
import type { VectorPath } from "../../../bindings/VectorPath";
import type { WarpStyle } from "../../../bindings/WarpStyle";
import { geometryPath } from "../vector/shapeGeometry";

// what the type tool makes and edits: new text from the tool's settings, the names of
// opentype features, and finding a path under the pointer for text on a path

export type Pt = [number, number];

/** the settings new text starts with; the character and paragraph panels change them
 * when no text layer is picked */
export type TypeStyle = Pick<
  TextLayer,
  | "font"
  | "size"
  | "color"
  | "tracking"
  | "leading"
  | "align"
  | "paragraph"
  | "features"
  | "variations"
>;

export const defaultTypeStyle: TypeStyle = {
  font: { family: "sans-serif", weight: 400, italic: false },
  size: 48,
  color: [0, 0, 0, 1],
  tracking: 0,
  leading: null,
  align: "left",
  paragraph: { indentLeft: 0, indentRight: 0, indentFirst: 0, spaceBefore: 0, spaceAfter: 0 },
  features: {},
  variations: {},
};

/** the style part of a text layer, for the panels */
export function styleOf(t: TextLayer): TypeStyle {
  return {
    font: t.font,
    size: t.size,
    color: t.color,
    tracking: t.tracking,
    leading: t.leading,
    align: t.align,
    paragraph: t.paragraph,
    features: t.features,
    variations: t.variations,
  };
}

/** new point text with its baseline at a point, or paragraph text in a box */
export function newText(
  style: TypeStyle,
  at: Pt,
  box: [number, number, number, number] | null,
): TextLayer {
  return {
    ...style,
    text: "",
    frame: box
      ? { type: "box", x: box[0], y: box[1], w: box[2], h: box[3] }
      : { type: "point", x: at[0], y: at[1] },
    warp: null,
    transform: [1, 0, 0, 1, 0, 0],
    missingFont: false,
  };
}

/** new text along a path, starting `offset` pixels along it */
export function textOnPath(style: TypeStyle, path: VectorPath, offset: number): TextLayer {
  return {
    ...newText(style, [0, 0], null),
    frame: { type: "path", path, offset },
  };
}

/** a box from where a drag started to where it is now, never inside out */
export function dragBox(a: Pt, b: Pt): [number, number, number, number] {
  return [Math.min(a[0], b[0]), Math.min(a[1], b[1]), Math.abs(b[0] - a[0]), Math.abs(b[1] - a[1])];
}

/** the corners of a paragraph box after the layer's transform, for drawing its frame */
export function frameCorners(t: TextLayer): Pt[] | null {
  if (t.frame.type !== "box") return null;
  const { x, y, w, h } = t.frame;
  const [a, b, c, d, e, f] = t.transform;
  const map = ([px, py]: Pt): Pt => [a * px + c * py + e, b * px + d * py + f];
  return [map([x, y]), map([x + w, y]), map([x + w, y + h]), map([x, y + h])];
}

/** the opentype features the character panel offers by name; others show their tag */
export const FEATURE_NAMES: Record<string, string> = {
  liga: "Standard ligatures",
  dlig: "Discretionary ligatures",
  calt: "Contextual alternates",
  kern: "Kerning",
  smcp: "Small caps",
  c2sc: "Capitals to small caps",
  case: "Case sensitive forms",
  swsh: "Swashes",
  salt: "Stylistic alternates",
  titl: "Titling",
  onum: "Old style figures",
  lnum: "Lining figures",
  tnum: "Tabular figures",
  pnum: "Proportional figures",
  zero: "Slashed zero",
  frac: "Fractions",
  sups: "Superscript",
  subs: "Subscript",
  ordn: "Ordinals",
};

/** features on by default in shaping, so a missing entry reads as on */
const ON_BY_DEFAULT = new Set(["liga", "calt", "kern"]);

export function featureName(tag: string): string {
  const named = FEATURE_NAMES[tag];
  if (named) return named;
  const set = /^ss(\d\d)$/.exec(tag);
  if (set) return `Stylistic set ${String(Number(set[1]))}`;
  const cv = /^cv(\d\d)$/.exec(tag);
  if (cv) return `Character variant ${String(Number(cv[1]))}`;
  return tag;
}

export function featureOn(features: Record<string, number | undefined>, tag: string): boolean {
  const v = features[tag];
  return v === undefined ? ON_BY_DEFAULT.has(tag) : v > 0;
}

/** the features worth showing for a font, the named ones first */
export function featureList(available: readonly string[]): string[] {
  const shown = available.filter((t) => t in FEATURE_NAMES || /^(ss|cv)\d\d$/.test(t));
  const rank = (t: string) => {
    const keys = Object.keys(FEATURE_NAMES);
    const i = keys.indexOf(t);
    return i < 0 ? keys.length : i;
  };
  // kerning is always there: it is how the kerning menu works
  const all = shown.includes("kern") ? shown : ["kern", ...shown];
  return all.sort((a, b) => rank(a) - rank(b) || a.localeCompare(b));
}

export const WARP_STYLES: [WarpStyle, string][] = [
  ["arc", "Arc"],
  ["arch", "Arch"],
  ["bulge", "Bulge"],
  ["flag", "Flag"],
  ["wave", "Wave"],
  ["fish", "Fish"],
  ["rise", "Rise"],
  ["squeeze", "Squeeze"],
  ["inflate", "Inflate"],
];

/** the text layer at a point, topmost first: what a type tool click or a double click edits */
export function textLayerAt(state: ImageState, p: Pt, slack = 4): LayerState | null {
  let found: LayerState | null = null;
  const walk = (list: LayerState[]) => {
    for (const l of list) {
      if (!l.visible) continue;
      if (l.text) {
        const b = l.bounds;
        if (
          p[0] >= b.x - slack &&
          p[0] <= b.x + b.w + slack &&
          p[1] >= b.y - slack &&
          p[1] <= b.y + b.h + slack
        ) {
          // later layers are above earlier ones
          found = l;
        }
      }
      walk(l.children);
    }
  };
  walk(state.layers);
  return found;
}

/** a subpath as points, curves cut into short pieces the way the engine cuts them */
export function flatten(sub: SubPath): Pt[] {
  const nodes = sub.nodes;
  const first = nodes[0];
  if (!first) return [];
  const out: Pt[] = [[first.at[0], first.at[1]]];
  const count = sub.closed ? nodes.length : nodes.length - 1;
  const len = (a: Pt, b: Pt) => Math.hypot(a[0] - b[0], a[1] - b[1]);
  for (let i = 0; i < count; i++) {
    const a = nodes[i];
    const b = nodes[(i + 1) % nodes.length];
    if (!a || !b) continue;
    const p0 = a.at;
    const p1 = a.handleOut;
    const p2 = b.handleIn;
    const p3 = b.at;
    const rough = len(p0, p1) + len(p1, p2) + len(p2, p3);
    const straight = p0[0] === p1[0] && p0[1] === p1[1] && p2[0] === p3[0] && p2[1] === p3[1];
    if (rough < 1e-3 || straight) {
      out.push([p3[0], p3[1]]);
      continue;
    }
    const n = Math.min(256, Math.max(1, Math.ceil(rough / 1.5)));
    for (let k = 1; k <= n; k++) {
      const t = k / n;
      const u = 1 - t;
      const w = [u * u * u, 3 * u * u * t, 3 * u * t * t, t * t * t] as const;
      out.push([
        w[0] * p0[0] + w[1] * p1[0] + w[2] * p2[0] + w[3] * p3[0],
        w[0] * p0[1] + w[1] * p1[1] + w[2] * p2[1] + w[3] * p3[1],
      ]);
    }
  }
  const last = out.at(-1);
  if (sub.closed && out.length > 1 && last && last[0] === first.at[0] && last[1] === first.at[1]) {
    out.pop();
  }
  return out;
}

/** the nearest point on a polyline: how far away it is and how far along the line */
export function nearestOnLine(pts: readonly Pt[], p: Pt): { dist: number; along: number } {
  let best = { dist: Infinity, along: 0 };
  let walked = 0;
  for (let i = 0; i + 1 < pts.length; i++) {
    const a = pts[i] as Pt;
    const b = pts[i + 1] as Pt;
    const dx = b[0] - a[0];
    const dy = b[1] - a[1];
    const len = Math.hypot(dx, dy);
    const t =
      len > 0
        ? Math.min(1, Math.max(0, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (len * len)))
        : 0;
    const d = Math.hypot(p[0] - (a[0] + dx * t), p[1] - (a[1] + dy * t));
    if (d < best.dist) best = { dist: d, along: walked + len * t };
    walked += len;
  }
  return best;
}

/** every path the type tool can put text on: saved paths and shape layers drawn as paths */
export function typePaths(state: ImageState): { name: string; path: VectorPath }[] {
  // saved paths and the work path the pen draws, then every shape, drawn or live
  const out = state.paths.map((p) => ({ name: p.name, path: p.path }));
  const walk = (list: LayerState[]) => {
    for (const l of list) {
      if (l.visible && l.shape) {
        for (const item of l.shape.items)
          out.push({ name: l.name, path: geometryPath(item.geometry) });
      }
      if (l.visible && l.vectorMask) out.push({ name: l.name, path: l.vectorMask.path });
      walk(l.children);
    }
  };
  walk(state.layers);
  return out;
}

/** the path under a point, within `tolerance` document pixels, and how far along it.
 * text follows a path's first subpath, so that is the one that counts. */
export function pathAt(
  state: ImageState,
  p: Pt,
  tolerance: number,
): { path: VectorPath; offset: number; points: Pt[] } | null {
  let best: { path: VectorPath; offset: number; points: Pt[]; dist: number } | null = null;
  for (const { path } of typePaths(state)) {
    const sub = path.subpaths[0];
    if (!sub) continue;
    const points = flatten(sub);
    const hit = nearestOnLine(points, p);
    if (hit.dist <= tolerance && (!best || hit.dist < best.dist)) {
      best = { path, offset: hit.along, points, dist: hit.dist };
    }
  }
  return best && { path: best.path, offset: best.offset, points: best.points };
}
