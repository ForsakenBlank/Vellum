import type { CaretLine } from "../../../bindings/CaretLine";
import type { TextLayout } from "../../../bindings/TextLayout";

// the type tool's caret and selection maths. the engine lays the text out and gives a
// caret for every position (utf-16, like javascript strings): the bottom and top of the
// line there, warp and transform included. everything here works on those segments, so
// point text, paragraphs, text on a path and turned text all behave the same way.

export type Pt = [number, number];
/** a caret: bottom x y, then top x y, in document pixels */
export type Seg = [number, number, number, number];

/** where the caret is. a position where a wrapped line meets the next belongs to both;
 * `atEnd` keeps the caret at the end of the first (after End, or a click past the line) */
export interface Caret {
  index: number;
  atEnd: boolean;
}

function clamp(v: number, lo: number, hi: number) {
  return Math.min(hi, Math.max(lo, v));
}

/** the last position in the text the layout knows about */
export function layoutEnd(layout: TextLayout): number {
  return layout.lines.at(-1)?.end ?? 0;
}

/** which line a position is on */
export function lineOf(layout: TextLayout, index: number, atEnd = false): number {
  const lines = layout.lines;
  if (lines.length === 0) return -1;
  const i = clamp(index, 0, layoutEnd(layout));
  for (let n = 0; n < lines.length; n++) {
    const l = lines[n] as CaretLine;
    if (i < l.start || i > l.end) continue;
    // the meeting point of two lines goes to the second one unless asked otherwise
    const next = lines[n + 1];
    if (i === l.end && !atEnd && next?.start === i) continue;
    return n;
  }
  return lines.length - 1;
}

/** the caret segment at a position */
export function caretAt(layout: TextLayout, index: number, atEnd = false): Seg | null {
  const n = lineOf(layout, index, atEnd);
  const line = layout.lines[n];
  if (!line) return null;
  const k = clamp(index, line.start, line.end) - line.start;
  return line.carets[k] ?? line.carets.at(-1) ?? null;
}

function mid(s: Seg): Pt {
  return [(s[0] + s[2]) / 2, (s[1] + s[3]) / 2];
}

/** distance from a point to a segment */
export function distToSeg(p: Pt, s: Seg): number {
  const [ax, ay, bx, by] = s;
  const dx = bx - ax;
  const dy = by - ay;
  const len2 = dx * dx + dy * dy;
  const t = len2 > 0 ? clamp(((p[0] - ax) * dx + (p[1] - ay) * dy) / len2, 0, 1) : 0;
  return Math.hypot(p[0] - (ax + dx * t), p[1] - (ay + dy * t));
}

/** the position nearest a point in the document, eg where a click lands */
export function hitTest(layout: TextLayout, p: Pt): Caret {
  let best: Caret = { index: 0, atEnd: false };
  let bestD = Infinity;
  layout.lines.forEach((line, n) => {
    line.carets.forEach((c, k) => {
      const d = distToSeg(p, c);
      // ties go to the later line, so a click on a shared end starts the next line
      if (d < bestD - 1e-6) {
        bestD = d;
        const index = line.start + k;
        const next = layout.lines[n + 1];
        best = { index, atEnd: index === line.end && next?.start === index };
      }
    });
  });
  return best;
}

/** the unit vector along a line, from its first caret to its last */
function along(line: CaretLine): Pt {
  const a = line.carets[0] as Seg | undefined;
  const b = line.carets.at(-1) as Seg | undefined;
  if (!a || !b) return [1, 0];
  const [ax, ay] = mid(a);
  const [bx, by] = mid(b);
  const len = Math.hypot(bx - ax, by - ay);
  if (len < 1e-6) {
    // one caret: across is at right angles to the caret itself
    const h = Math.hypot(a[2] - a[0], a[3] - a[1]) || 1;
    return [-(a[3] - a[1]) / h, (a[2] - a[0]) / h];
  }
  return [(bx - ax) / len, (by - ay) / len];
}

/**
 * up or down a line. `goal` is where the caret wants to be across the line, kept between
 * presses so going through a short line does not lose the column.
 */
export function moveVertical(
  layout: TextLayout,
  from: Caret,
  dir: 1 | -1,
  goal: Pt | null,
): { caret: Caret; goal: Pt } {
  const n = lineOf(layout, from.index, from.atEnd);
  const here = caretAt(layout, from.index, from.atEnd);
  const want = goal ?? (here ? mid(here) : ([0, 0] as Pt));
  const target = layout.lines[n + dir];
  if (!target) {
    // past the first or last line goes to the very start or end, like other editors
    return { caret: { index: dir < 0 ? 0 : layoutEnd(layout), atEnd: false }, goal: want };
  }
  const current = layout.lines[n];
  const u = current ? along(current) : along(target);
  let bestK = 0;
  let bestD = Infinity;
  target.carets.forEach((c, k) => {
    const [mx, my] = mid(c);
    const d = Math.abs((mx - want[0]) * u[0] + (my - want[1]) * u[1]);
    if (d < bestD - 1e-6) {
      bestD = d;
      bestK = k;
    }
  });
  const index = target.start + bestK;
  const next = layout.lines[n + dir + 1];
  return {
    caret: { index, atEnd: index === target.end && next?.start === index },
    goal: want,
  };
}

/** the start of the line the caret is on */
export function lineStart(layout: TextLayout, from: Caret): Caret {
  const line = layout.lines[lineOf(layout, from.index, from.atEnd)];
  return { index: line?.start ?? 0, atEnd: false };
}

/** the end of the line the caret is on, before any spaces a wrapped line ends with */
export function lineEnd(layout: TextLayout, from: Caret, text: string): Caret {
  const n = lineOf(layout, from.index, from.atEnd);
  const line = layout.lines[n];
  if (!line) return { index: text.length, atEnd: false };
  const wrapped = layout.lines[n + 1]?.start === line.end;
  if (!wrapped) return { index: line.end, atEnd: false };
  let end = line.end;
  while (end > line.start && /\s/.test(text[end - 1] ?? "")) end--;
  // a line of only spaces still ends at its end
  if (end === line.start) end = line.end;
  return { index: end, atEnd: end === line.end };
}

type Seg8 = { segment: string; index: number; isWordLike?: boolean };

function segments(text: string, granularity: "grapheme" | "word"): Seg8[] {
  if (typeof Intl.Segmenter === "function") {
    return Array.from(new Intl.Segmenter(undefined, { granularity }).segment(text));
  }
  // without a segmenter: code points, and runs of letters and digits as words
  const out: Seg8[] = [];
  if (granularity === "grapheme") {
    let i = 0;
    for (const ch of text) {
      out.push({ segment: ch, index: i });
      i += ch.length;
    }
    return out;
  }
  for (const m of text.matchAll(/[\p{L}\p{N}_']+|\s+|[^\p{L}\p{N}_'\s]/gu)) {
    out.push({ segment: m[0], index: m.index, isWordLike: /[\p{L}\p{N}]/u.test(m[0]) });
  }
  return out;
}

/** the position after the character (grapheme cluster) at `i` */
export function nextChar(text: string, i: number): number {
  if (i >= text.length) return text.length;
  for (const s of segments(text, "grapheme")) {
    if (s.index > i) return s.index;
  }
  return text.length;
}

/** the position before the character (grapheme cluster) ending at `i` */
export function prevChar(text: string, i: number): number {
  if (i <= 0) return 0;
  let last = 0;
  for (const s of segments(text, "grapheme")) {
    if (s.index >= i) break;
    last = s.index;
  }
  return last;
}

/** ctrl right: the start of the next word, or the end */
export function nextWord(text: string, i: number): number {
  for (const s of segments(text, "word")) {
    if (s.index > i && !/^\s+$/.test(s.segment)) return s.index;
  }
  return text.length;
}

/** ctrl left: the start of this word, or of the one before */
export function prevWord(text: string, i: number): number {
  let best = 0;
  for (const s of segments(text, "word")) {
    if (s.index >= i) break;
    if (s.isWordLike || !/^\s+$/.test(s.segment)) best = s.index;
  }
  return best;
}

/** the word (or run of spaces or punctuation) a double click at `i` selects */
export function wordAt(text: string, i: number): [number, number] {
  if (text.length === 0) return [0, 0];
  const words = segments(text, "word");
  const at = clamp(i, 0, text.length);
  let hit: Seg8 | undefined;
  let before: Seg8 | undefined;
  for (const s of words) {
    const end = s.index + s.segment.length;
    if (at === end && s.isWordLike) before = s;
    if (at >= s.index && at < end) {
      hit = s;
      break;
    }
  }
  // right after a word, the word is what is meant rather than the space after it
  if (before && !hit?.isWordLike) hit = before;
  hit ??= words.at(-1);
  return hit ? [hit.index, hit.index + hit.segment.length] : [at, at];
}

/** the paragraph a triple click at `i` selects, without its line break */
export function paragraphAt(text: string, i: number): [number, number] {
  const at = clamp(i, 0, text.length);
  const start = text.lastIndexOf("\n", at - 1) + 1;
  const nl = text.indexOf("\n", at);
  return [start, nl < 0 ? text.length : nl];
}

/**
 * the selection between two positions as outlines to fill, one per line it touches. each
 * follows the tops and bottoms of the carets, so it bends with text on a path or a warp.
 */
export function selectionShapes(layout: TextLayout, a: number, b: number): Pt[][] {
  const lo = Math.min(a, b);
  const hi = Math.max(a, b);
  if (lo === hi) return [];
  const out: Pt[][] = [];
  for (const line of layout.lines) {
    const s = Math.max(lo, line.start);
    const e = Math.min(hi, line.end);
    if (s >= e) continue;
    const segs = line.carets.slice(s - line.start, e - line.start + 1) as Seg[];
    const tops: Pt[] = segs.map((c) => [c[2], c[3]]);
    const bottoms: Pt[] = segs.map((c) => [c[0], c[1]]);
    out.push([...tops, ...bottoms.reverse()]);
  }
  return out;
}

/** the box around every caret, x0 y0 x1 y1, or null for an empty layout */
export function layoutBounds(layout: TextLayout): [number, number, number, number] | null {
  let x0 = Infinity;
  let y0 = Infinity;
  let x1 = -Infinity;
  let y1 = -Infinity;
  for (const line of layout.lines) {
    for (const c of line.carets) {
      x0 = Math.min(x0, c[0], c[2]);
      x1 = Math.max(x1, c[0], c[2]);
      y0 = Math.min(y0, c[1], c[3]);
      y1 = Math.max(y1, c[1], c[3]);
    }
  }
  return x0 <= x1 ? [x0, y0, x1, y1] : null;
}

/** typing or pasting over a selection: the new text and where the caret ends up */
export function replaceRange(
  text: string,
  a: number,
  b: number,
  insert: string,
): { text: string; caret: number } {
  const lo = clamp(Math.min(a, b), 0, text.length);
  const hi = clamp(Math.max(a, b), 0, text.length);
  return { text: text.slice(0, lo) + insert + text.slice(hi), caret: lo + insert.length };
}
