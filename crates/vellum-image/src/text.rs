//! text layers: point text, paragraph text in a box, and text along a path, with warps,
//! opentype features and variable font axes.
//!
//! text is shaped by rustybuzz (the harfbuzz algorithms in rust), so ligatures, kerning,
//! small caps and stylistic sets work the way they do in other apps. glyph outlines come
//! from ttf-parser with the font's variation axes applied, are placed by the layout, bent
//! by the warp if there is one, and filled by the same anti aliased filler as shapes. the
//! warp moves outline points rather than pixels, so warped text stays sharp.
//!
//! a text layer keeps the pixels it was last drawn with. when its font is missing on this
//! machine the pixels stay as they were until the font is replaced or downloaded.

use std::collections::BTreeMap;

use rustybuzz::ttf_parser::{GlyphId, OutlineBuilder, Tag};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vellum_gpu::IRect;

use crate::fonts::{self, FontRef};
use crate::raster::{Depth, Raster};
use crate::vector::{Affine, FillRule, VectorPath, apply, fill};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
    /// spread full lines to both edges (paragraph text)
    Justify,
}

/// where the text sits
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", tag = "type")]
#[ts(export)]
pub enum TextFrame {
    /// one line per paragraph, from a baseline point
    Point { x: f32, y: f32 },
    /// lines wrap inside a box
    Box { x: f32, y: f32, w: f32, h: f32 },
    /// along a path, starting `offset` pixels along it
    Path { path: VectorPath, offset: f32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum WarpStyle {
    #[default]
    Arc,
    Arch,
    Bulge,
    Flag,
    Wave,
    Fish,
    Rise,
    Squeeze,
    Inflate,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TextWarp {
    pub style: WarpStyle,
    /// -100 to 100
    pub bend: f32,
    /// -100 to 100
    #[serde(default)]
    pub horizontal: f32,
    /// -100 to 100
    #[serde(default)]
    pub vertical: f32,
}

/// indents and the space around paragraphs, in pixels
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct Paragraph {
    pub indent_left: f32,
    pub indent_right: f32,
    /// added to the left indent on the first line of each paragraph, can be negative
    pub indent_first: f32,
    pub space_before: f32,
    pub space_after: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TextLayer {
    pub text: String,
    pub font: FontRef,
    /// pixels
    pub size: f32,
    /// straight srgb
    pub color: [f32; 4],
    /// thousandths of an em added between letters
    #[serde(default)]
    pub tracking: f32,
    /// pixels between baselines; none is 1.2 times the size
    #[serde(default)]
    pub leading: Option<f32>,
    #[serde(default)]
    pub align: TextAlign,
    /// indents and paragraph spacing, for point and paragraph text
    #[serde(default)]
    pub paragraph: Paragraph,
    pub frame: TextFrame,
    /// opentype features switched on or off, eg `liga` 0, `smcp` 1, `ss01` 1
    #[serde(default)]
    pub features: BTreeMap<String, u32>,
    /// variable font axes, eg `wght` 650
    #[serde(default)]
    pub variations: BTreeMap<String, f32>,
    #[serde(default)]
    pub warp: Option<TextWarp>,
    /// applied after layout, so text can be turned and skewed and stay text
    #[serde(default = "identity")]
    pub transform: Affine,
    /// set when the font was not found the last time the text was drawn
    #[serde(default)]
    pub missing_font: bool,
}

fn identity() -> Affine {
    [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]
}

impl TextLayer {
    pub fn point(text: impl Into<String>, x: f32, y: f32, size: f32) -> Self {
        Self {
            text: text.into(),
            font: FontRef::default(),
            size,
            color: [0.0, 0.0, 0.0, 1.0],
            tracking: 0.0,
            leading: None,
            align: TextAlign::Left,
            paragraph: Paragraph::default(),
            frame: TextFrame::Point { x, y },
            features: BTreeMap::new(),
            variations: BTreeMap::new(),
            warp: None,
            transform: identity(),
            missing_font: false,
        }
    }

    pub fn leading(&self) -> f32 {
        self.leading.unwrap_or(self.size * 1.2)
    }

    /// moves, scales, turns or skews the text after layout
    pub fn then(&mut self, m: &Affine) {
        let [a, b, c, d, e, f] = self.transform;
        let [ma, mb, mc, md, me, mf] = *m;
        self.transform = [
            ma * a + mc * b,
            mb * a + md * b,
            ma * c + mc * d,
            mb * c + md * d,
            ma * e + mc * f + me,
            mb * e + md * f + mf,
        ];
    }
}

fn tag(s: &str) -> Option<Tag> {
    let b = s.as_bytes();
    (b.len() == 4).then(|| Tag::from_bytes(&[b[0], b[1], b[2], b[3]]))
}

/// collects a glyph's outline as straight pieces in document space
struct Outline<'a> {
    contours: &'a mut Vec<Vec<[f64; 2]>>,
    current: Vec<[f64; 2]>,
    map: &'a dyn Fn(f32, f32) -> [f64; 2],
    last: [f32; 2],
    /// pieces per curve, from the glyph's size on screen
    steps: usize,
}

impl Outline<'_> {
    fn flush(&mut self) {
        if self.current.len() >= 3 {
            self.contours.push(std::mem::take(&mut self.current));
        } else {
            self.current.clear();
        }
    }
}

impl OutlineBuilder for Outline<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.flush();
        self.current.push((self.map)(x, y));
        self.last = [x, y];
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.current.push((self.map)(x, y));
        self.last = [x, y];
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let p0 = self.last;
        for i in 1..=self.steps {
            let t = i as f32 / self.steps as f32;
            let u = 1.0 - t;
            let px = u * u * p0[0] + 2.0 * u * t * x1 + t * t * x;
            let py = u * u * p0[1] + 2.0 * u * t * y1 + t * t * y;
            self.current.push((self.map)(px, py));
        }
        self.last = [x, y];
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let p0 = self.last;
        for i in 1..=self.steps {
            let t = i as f32 / self.steps as f32;
            let u = 1.0 - t;
            let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            let px = a * p0[0] + b * x1 + c * x2 + d * x;
            let py = a * p0[1] + b * y1 + c * y2 + d * y;
            self.current.push((self.map)(px, py));
        }
        self.last = [x, y];
    }
    fn close(&mut self) {
        self.flush();
    }
}

/// one shaped glyph: id, x and y offset from the line's start, advance, whether it is a
/// space (justified lines stretch at those), and the byte in the line's text it came from
#[derive(Clone, Copy)]
struct Placed {
    gid: u16,
    x: f32,
    y: f32,
    advance: f32,
    space: bool,
    cluster: usize,
}

/// a shaped line: glyphs and where each sits, in pixels from the line's start
struct Line {
    glyphs: Vec<Placed>,
    width: f32,
    spaces: usize,
}

impl Line {
    /// where a caret sits at each char boundary of `text` (the text this line was shaped
    /// from), in pixels from the line's start. `shift` is how far each glyph was pushed
    /// along, for justified lines. clusters with several characters (ligatures) share
    /// their glyph's width evenly, and right to left runs measure from the right.
    fn carets(&self, text: &str, shift: &[f32]) -> Vec<(usize, f32)> {
        let mut spans: BTreeMap<usize, (f32, f32)> = BTreeMap::new();
        for (i, g) in self.glyphs.iter().enumerate() {
            let left = g.x + shift.get(i).copied().unwrap_or(0.0);
            let e = spans.entry(g.cluster).or_insert((left, left + g.advance));
            e.0 = e.0.min(left);
            e.1 = e.1.max(left + g.advance);
        }
        let rtl = self.glyphs.len() > 1
            && self.glyphs.first().map(|g| g.cluster) > self.glyphs.last().map(|g| g.cluster);
        let (lo, hi) = spans
            .values()
            .fold((0.0f32, 0.0f32), |(lo, hi), s| (lo.min(s.0), hi.max(s.1)));
        let starts: Vec<usize> = spans.keys().copied().collect();
        let mut out = Vec::new();
        for (b, _) in text.char_indices() {
            // the cluster this char belongs to: the last one starting at or before it
            let k = starts.partition_point(|&c| c <= b);
            let Some(&c) = k.checked_sub(1).and_then(|k| starts.get(k)) else {
                out.push((b, if rtl { hi } else { lo }));
                continue;
            };
            let next = starts.get(k).copied().unwrap_or(text.len());
            let (left, right) = spans[&c];
            let chars = text.get(c..next).map_or(1, |s| s.chars().count()).max(1);
            let before = text.get(c..b).map_or(0, |s| s.chars().count());
            let f = before as f32 / chars as f32;
            let x = if rtl {
                right - f * (right - left)
            } else {
                left + f * (right - left)
            };
            out.push((b, x));
        }
        out.push((text.len(), if rtl { lo } else { hi }));
        out
    }
}

struct Shaper<'a> {
    face: rustybuzz::Face<'a>,
    features: Vec<rustybuzz::Feature>,
    scale: f32,
    tracking: f32,
}

impl Shaper<'_> {
    fn line(&self, text: &str) -> Line {
        let mut buf = rustybuzz::UnicodeBuffer::new();
        buf.push_str(text);
        buf.guess_segment_properties();
        let out = rustybuzz::shape(&self.face, &self.features, buf);
        let mut pen = 0.0;
        let mut glyphs = Vec::with_capacity(out.len());
        let mut spaces = 0;
        for (info, pos) in out.glyph_infos().iter().zip(out.glyph_positions()) {
            let cluster = info.cluster as usize;
            let space = text
                .get(cluster..)
                .and_then(|s| s.chars().next())
                .is_some_and(char::is_whitespace);
            glyphs.push(Placed {
                gid: info.glyph_id as u16,
                x: pen + pos.x_offset as f32 * self.scale,
                y: pos.y_offset as f32 * self.scale,
                advance: pos.x_advance as f32 * self.scale,
                space,
                cluster,
            });
            pen += pos.x_advance as f32 * self.scale + self.tracking;
            spaces += usize::from(space);
        }
        Line {
            glyphs,
            width: (pen - self.tracking).max(0.0),
            spaces,
        }
    }

    /// greedy word wrap: as many words per line as fit, `first` wide on the first line
    /// and `rest` wide after it. gives each line's byte range in `para` without its
    /// trailing spaces, and where the next line starts.
    fn wrap(&self, para: &str, first: f32, rest: f32) -> Vec<(usize, usize, usize)> {
        let mut lines = Vec::new();
        let mut start = 0;
        let mut end = 0;
        for (at, word) in para.split_inclusive(' ').scan(0, |at, w| {
            let here = *at;
            *at += w.len();
            Some((here, w))
        }) {
            let width = if lines.is_empty() { first } else { rest };
            let trial = para[start..at + word.len()].trim_end();
            if end > start && self.line(trial).width > width {
                lines.push((start, start + para[start..end].trim_end().len(), at));
                start = at;
            }
            end = at + word.len();
        }
        lines.push((start, start + para[start..end].trim_end().len(), para.len()));
        lines
    }
}

/// a point along a polyline at distance `s`, with the direction there
fn along(pts: &[[f64; 2]], s: f32) -> ([f32; 2], [f32; 2]) {
    let mut walked = 0.0f32;
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = ((b[0] - a[0]).hypot(b[1] - a[1])) as f32;
        if walked + len >= s || len <= 0.0 {
            let t = if len > 0.0 { (s - walked) / len } else { 0.0 };
            let dir = if len > 0.0 {
                [(b[0] - a[0]) as f32 / len, (b[1] - a[1]) as f32 / len]
            } else {
                [1.0, 0.0]
            };
            return (
                [
                    a[0] as f32 + (b[0] - a[0]) as f32 * t,
                    a[1] as f32 + (b[1] - a[1]) as f32 * t,
                ],
                dir,
            );
        }
        walked += len;
    }
    let n = pts.len();
    if n >= 2 {
        let (a, b) = (pts[n - 2], pts[n - 1]);
        let len = ((b[0] - a[0]).hypot(b[1] - a[1]) as f32).max(1e-6);
        let dir = [(b[0] - a[0]) as f32 / len, (b[1] - a[1]) as f32 / len];
        let over = s - walked;
        return (
            [b[0] as f32 + dir[0] * over, b[1] as f32 + dir[1] * over],
            dir,
        );
    }
    ([0.0, 0.0], [1.0, 0.0])
}

/// bends a point of text in the box (cx, cy, half width, half height) by a warp
fn warp_point(w: &TextWarp, b: [f32; 4], p: [f64; 2]) -> [f64; 2] {
    let (cx, cy, hw, hh) = (b[0], b[1], b[2].max(1.0), b[3].max(1.0));
    let (mut x, mut y) = (p[0] as f32, p[1] as f32);
    let u = ((x - cx) / hw).clamp(-1.5, 1.5);
    let v = ((y - cy) / hh).clamp(-1.5, 1.5);
    let k = w.bend / 100.0;
    let pi = std::f32::consts::PI;
    // styles that bend the line curve by an amount that follows the text's width, like
    // a real arc, so a single long line bends as much as a block of text
    let amp = hh.max(hw * 0.3);
    match w.style {
        WarpStyle::Arc => y -= k * amp * (1.0 - u * u),
        WarpStyle::Arch => y -= k * amp * (1.0 - u * u) * (1.0 - v) * 0.75,
        WarpStyle::Bulge => y = cy + (y - cy) * (1.0 + k * (1.0 - u * u)),
        WarpStyle::Flag => y += k * amp * 0.5 * (pi * u).sin(),
        WarpStyle::Wave => y += k * amp * 0.5 * (pi * u + v).sin(),
        WarpStyle::Fish => y = cy + (y - cy) * (1.0 + k * (pi * u).cos() * 0.5),
        WarpStyle::Rise => y -= k * amp * u,
        WarpStyle::Squeeze => x = cx + (x - cx) * (1.0 - k * 0.5 * (1.0 - v * v)),
        WarpStyle::Inflate => {
            let s = 1.0 + k * 0.5 * (1.0 - u * u) * (1.0 - v * v);
            x = cx + (x - cx) * s;
            y = cy + (y - cy) * s;
        }
    }
    // perspective-like distortion: wider at one end, taller at one side
    let hd = w.horizontal / 100.0;
    let vd = w.vertical / 100.0;
    x = cx + (x - cx) * (1.0 + hd * v * 0.5);
    y = cy + (y - cy) * (1.0 + vd * u * 0.5);
    [f64::from(x), f64::from(y)]
}

/// what drawing a text layer gives: its pixels and whether its font was missing
pub struct Drawn {
    pub pixels: Raster,
    pub missing_font: bool,
    pub bounds: IRect,
}

/// one line of text as the type tool sees it: which part of the text it holds and where
/// a caret stands at each position, so the window can draw the caret and the selection
/// and turn clicks into positions
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CaretLine {
    /// the first and last caret position on the line, in utf-16 code units like the
    /// window's strings. a wrapped line ends where the next one starts.
    pub start: u32,
    pub end: u32,
    /// a caret for each position from start to end: the bottom (descender) and top
    /// (ascender) of the line there, x0 y0 x1 y1 in document pixels, warp and transform
    /// included
    pub carets: Vec<[f32; 4]>,
}

/// where the carets of a text layer go
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TextLayout {
    pub lines: Vec<CaretLine>,
    pub missing_font: bool,
}

/// a caret's bottom and top, before the warp and transform
type Caret = [[f64; 2]; 2];

/// a line's first and last byte, and a caret for each char boundary between them
type CaretRow = (usize, usize, Vec<(usize, Caret)>);

struct Built {
    contours: Vec<Vec<[f64; 2]>>,
    missing: bool,
    lines: Vec<CaretRow>,
}

/// the outlines of a text layer in document space, and whether its font was missing
pub fn outlines(t: &TextLayer) -> (Vec<Vec<[f64; 2]>>, bool) {
    let b = build(t, false);
    (b.contours, b.missing)
}

/// where the type tool's caret can stand in a text layer
pub fn layout(t: &TextLayer) -> TextLayout {
    let b = build(t, true);
    // byte offsets to utf-16 positions
    let mut utf16 = vec![0u32; t.text.len() + 1];
    let mut n = 0u32;
    for (i, c) in t.text.char_indices() {
        utf16[i] = n;
        n += c.len_utf16() as u32;
    }
    utf16[t.text.len()] = n;
    let lines = b
        .lines
        .into_iter()
        .map(|(start, end, carets)| {
            let (s, e) = (utf16[start], utf16[end]);
            let mut out = vec![[0.0f32; 4]; (e - s) as usize + 1];
            let mut last = None;
            for (byte, [bottom, top]) in &carets {
                let at = (utf16[*byte] - s) as usize;
                let c = [
                    bottom[0] as f32,
                    bottom[1] as f32,
                    top[0] as f32,
                    top[1] as f32,
                ];
                if let Some(slot) = out.get_mut(at) {
                    *slot = c;
                }
                // the second half of a surrogate pair stands with its first half
                if let Some(slot) = out.get_mut(at + 1) {
                    *slot = c;
                }
                last = Some(c);
            }
            if let (Some(c), Some(slot)) = (last, out.last_mut()) {
                *slot = c;
            }
            CaretLine {
                start: s,
                end: e,
                carets: out,
            }
        })
        .collect();
    TextLayout {
        lines,
        missing_font: b.missing,
    }
}

fn build(t: &TextLayer, want_carets: bool) -> Built {
    let empty = |missing| Built {
        contours: Vec::new(),
        missing,
        lines: Vec::new(),
    };
    let Some((face_data, missing)) = fonts::resolve(&t.font) else {
        return empty(true);
    };
    let Some(mut face) = rustybuzz::Face::from_slice(&face_data.data, face_data.index) else {
        return empty(true);
    };
    let vars: Vec<rustybuzz::Variation> = t
        .variations
        .iter()
        .filter_map(|(k, v)| tag(k).map(|tag| rustybuzz::Variation { tag, value: *v }))
        .collect();
    if !vars.is_empty() {
        face.set_variations(&vars);
    }
    let upem = (face.units_per_em() as f32).max(1.0);
    let size = t.size.max(0.5);
    let scale = size / upem;
    let features: Vec<rustybuzz::Feature> = t
        .features
        .iter()
        .filter_map(|(k, v)| tag(k).map(|tag| rustybuzz::Feature::new(tag, *v, ..)))
        .collect();
    let ascent = f32::from(face.ascender()) * scale;
    let descent = -f32::from(face.descender()) * scale;
    let shaper = Shaper {
        face,
        features,
        scale,
        tracking: t.tracking / 1000.0 * size,
    };
    let leading = t.leading();
    let steps = ((size / 8.0).ceil() as usize).clamp(3, 24);
    let mut contours: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut lines_out: Vec<CaretRow> = Vec::new();
    // every glyph goes through one placing function: from glyph units to document pixels
    let mut place = |gid: u16, map: &dyn Fn(f32, f32) -> [f64; 2]| {
        let mut o = Outline {
            contours: &mut contours,
            current: Vec::new(),
            map,
            last: [0.0, 0.0],
            steps,
        };
        shaper.face.outline_glyph(GlyphId(gid), &mut o);
        o.flush();
    };
    let p = &t.paragraph;
    match &t.frame {
        TextFrame::Point { x, y } | TextFrame::Box { x, y, .. } => {
            let (bx, width, top) = match &t.frame {
                TextFrame::Box { w, .. } => (*x, Some(*w), *y + ascent),
                _ => (*x, None, *y),
            };
            // each line: drawn bytes, where its carets end, last line of its paragraph,
            // its indent, and how far its baseline is pushed down by paragraph spacing
            struct Row {
                start: usize,
                end: usize,
                caret_end: usize,
                last: bool,
                indent: f32,
                drop: f32,
            }
            let mut rows: Vec<Row> = Vec::new();
            let mut drop = 0.0;
            let mut offset = 0;
            for (n, para) in t.text.split('\n').enumerate() {
                if n > 0 {
                    drop += p.space_after + p.space_before;
                }
                let first = p.indent_left + p.indent_first;
                match width {
                    Some(w) => {
                        let rest_w = w - p.indent_left - p.indent_right;
                        let wrapped = shaper.wrap(para, rest_w - p.indent_first, rest_w);
                        let count = wrapped.len();
                        for (i, (s, e, next)) in wrapped.into_iter().enumerate() {
                            rows.push(Row {
                                start: offset + s,
                                end: offset + e,
                                caret_end: offset + next,
                                last: i + 1 == count,
                                indent: if i == 0 { first } else { p.indent_left },
                                drop,
                            });
                        }
                    }
                    None => rows.push(Row {
                        start: offset,
                        end: offset + para.len(),
                        caret_end: offset + para.len(),
                        last: true,
                        indent: first,
                        drop,
                    }),
                }
                offset += para.len() + 1;
            }
            for (i, row) in rows.iter().enumerate() {
                let text = &t.text[row.start..row.end];
                let line = shaper.line(text);
                let baseline = top + i as f32 * leading + row.drop;
                let box_w = width.unwrap_or(0.0);
                let room = box_w - row.indent - p.indent_right;
                let mut extra = 0.0;
                let start = match t.align {
                    TextAlign::Left => bx + row.indent,
                    TextAlign::Center if width.is_some() => {
                        bx + row.indent + (room - line.width) / 2.0
                    }
                    TextAlign::Center => {
                        bx - line.width / 2.0 + (row.indent - p.indent_right) / 2.0
                    }
                    TextAlign::Right if width.is_some() => bx + box_w - p.indent_right - line.width,
                    TextAlign::Right => bx - line.width - p.indent_right,
                    TextAlign::Justify => {
                        if width.is_some() && !row.last && line.spaces > 0 {
                            extra = (room - line.width) / line.spaces as f32;
                        }
                        bx + row.indent
                    }
                };
                let mut shift = 0.0;
                let mut shifts = Vec::with_capacity(line.glyphs.len());
                for g in &line.glyphs {
                    let ox = start + g.x + shift;
                    let oy = baseline - g.y;
                    shifts.push(shift);
                    place(g.gid, &|ux, uy| {
                        [f64::from(ox + ux * scale), f64::from(oy - uy * scale)]
                    });
                    if g.space {
                        shift += extra;
                    }
                }
                if want_carets {
                    let mut carets: Vec<(usize, Caret)> = line
                        .carets(text, &shifts)
                        .into_iter()
                        .map(|(b, x)| {
                            let x = f64::from(start + x);
                            (
                                row.start + b,
                                [
                                    [x, f64::from(baseline + descent)],
                                    [x, f64::from(baseline - ascent)],
                                ],
                            )
                        })
                        .collect();
                    // trailing spaces the line does not draw stand at its end
                    let tail = carets.last().map(|c| c.1);
                    if let Some(c) = tail {
                        for (b, _) in t.text[row.end..row.caret_end].char_indices().skip(1) {
                            carets.push((row.end + b, c));
                        }
                        if row.caret_end > row.end {
                            carets.push((row.caret_end, c));
                        }
                    }
                    lines_out.push((row.start, row.caret_end, carets));
                }
            }
        }
        TextFrame::Path { path, offset } => {
            let flat = t.text.replace('\n', " ");
            let line = shaper.line(&flat);
            let pts: Vec<[f64; 2]> = path
                .subpaths
                .first()
                .map(|s| s.flatten())
                .unwrap_or_default();
            if pts.len() >= 2 {
                let total: f32 = pts
                    .windows(2)
                    .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]) as f32)
                    .sum();
                let start = match t.align {
                    TextAlign::Center => offset + (total - line.width) / 2.0,
                    TextAlign::Right => offset + total - line.width,
                    _ => *offset,
                };
                for g in &line.glyphs {
                    let mid = start + g.x + g.advance / 2.0;
                    let (at, dir) = along(&pts, mid);
                    let half = g.advance / 2.0;
                    let gy = g.y;
                    place(g.gid, &|ux, uy| {
                        let lx = ux * scale - half;
                        let ly = -(uy * scale) - gy;
                        [
                            f64::from(at[0] + dir[0] * lx - dir[1] * ly),
                            f64::from(at[1] + dir[1] * lx + dir[0] * ly),
                        ]
                    });
                }
                if want_carets {
                    let carets = line
                        .carets(&flat, &[])
                        .into_iter()
                        .map(|(b, x)| {
                            let (at, dir) = along(&pts, start + x);
                            // the normal points below the line, like y does
                            let n = [-dir[1], dir[0]];
                            let bottom = [at[0] + n[0] * descent, at[1] + n[1] * descent];
                            let top = [at[0] - n[0] * ascent, at[1] - n[1] * ascent];
                            (
                                b,
                                [
                                    [f64::from(bottom[0]), f64::from(bottom[1])],
                                    [f64::from(top[0]), f64::from(top[1])],
                                ],
                            )
                        })
                        .collect();
                    lines_out.push((0, flat.len(), carets));
                }
            }
        }
    }
    if let Some(w) = &t.warp
        && (w.bend != 0.0 || w.horizontal != 0.0 || w.vertical != 0.0)
    {
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for p in contours.iter().flatten() {
            x0 = x0.min(p[0]);
            y0 = y0.min(p[1]);
            x1 = x1.max(p[0]);
            y1 = y1.max(p[1]);
        }
        if x0 < x1 {
            let b = [
                ((x0 + x1) / 2.0) as f32,
                ((y0 + y1) / 2.0) as f32,
                ((x1 - x0) / 2.0) as f32,
                ((y1 - y0) / 2.0) as f32,
            ];
            for p in contours.iter_mut().flatten() {
                *p = warp_point(w, b, *p);
            }
            for (_, _, carets) in &mut lines_out {
                for (_, c) in carets.iter_mut() {
                    *c = [warp_point(w, b, c[0]), warp_point(w, b, c[1])];
                }
            }
        }
    }
    if t.transform != identity() {
        let map = |p: [f64; 2]| {
            let q = apply(&t.transform, [p[0] as f32, p[1] as f32]);
            [f64::from(q[0]), f64::from(q[1])]
        };
        for p in contours.iter_mut().flatten() {
            *p = map(*p);
        }
        for (_, _, carets) in &mut lines_out {
            for (_, c) in carets.iter_mut() {
                *c = [map(c[0]), map(c[1])];
            }
        }
    }
    Built {
        contours,
        missing,
        lines: lines_out,
    }
}

/// draws a text layer into straight colour. colours go through `to_doc`.
pub fn draw(
    t: &TextLayer,
    depth: Depth,
    clip: IRect,
    to_doc: &dyn Fn([f32; 4]) -> [f32; 4],
) -> Drawn {
    let (contours, missing) = outlines(t);
    let cover = fill(&contours, FillRule::NonZero, clip);
    let bounds = cover.content_bounds();
    let c = to_doc(t.color);
    let mut pixels = Raster::rgba(depth);
    pixels.update(bounds, |x, y, px| {
        let a = cover.get(x, y, 0) * c[3];
        if a > 0.0 {
            px.copy_from_slice(&[c[0], c[1], c[2], a]);
        }
    });
    Drawn {
        pixels,
        missing_font: missing,
        bounds,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn have_fonts() -> bool {
        fonts::resolve(&FontRef::default()).is_some()
    }

    fn ink(r: &Raster) -> f32 {
        let b = r.content_bounds();
        let mut s = 0.0;
        for y in b.y..b.bottom() {
            for x in b.x..b.right() {
                s += r.get(x, y, 3);
            }
        }
        s
    }

    fn big() -> IRect {
        IRect::new(-500, -500, 3000, 3000)
    }

    #[test]
    fn point_text_draws_on_its_baseline() {
        if !have_fonts() {
            return;
        }
        let t = TextLayer::point("Hello", 10.0, 50.0, 32.0);
        let d = draw(&t, Depth::U8, big(), &|c| c);
        assert!(!d.missing_font);
        assert!(d.bounds.bottom() <= 52 && d.bounds.y > 10, "{:?}", d.bounds);
        assert!(d.bounds.x >= 10 && d.bounds.w > 40);
        let mut wide = t.clone();
        wide.tracking = 200.0;
        assert!(draw(&wide, Depth::U8, big(), &|c| c).bounds.w > d.bounds.w);
    }

    #[test]
    fn paragraphs_wrap_and_align() {
        if !have_fonts() {
            return;
        }
        let mut t = TextLayer::point("one two three four five six seven eight", 0.0, 0.0, 20.0);
        t.frame = TextFrame::Box {
            x: 0.0,
            y: 0.0,
            w: 120.0,
            h: 400.0,
        };
        let d = draw(&t, Depth::U8, big(), &|c| c);
        assert!(d.bounds.right() <= 122, "{:?}", d.bounds);
        assert!(d.bounds.h > 60, "wrapped onto several lines");
        t.align = TextAlign::Right;
        let r = draw(&t, Depth::U8, big(), &|c| c);
        assert!(r.bounds.right() >= 115);
    }

    #[test]
    fn warps_paths_and_missing_fonts() {
        if !have_fonts() {
            return;
        }
        let mut t = TextLayer::point("Warped", 0.0, 100.0, 40.0);
        let plain = draw(&t, Depth::U8, big(), &|c| c);
        t.warp = Some(TextWarp {
            style: WarpStyle::Arc,
            bend: 50.0,
            horizontal: 0.0,
            vertical: 0.0,
        });
        let bent = draw(&t, Depth::U8, big(), &|c| c);
        // the middle of the line rises while the ends stay put
        assert!(
            bent.bounds.y + 4 < plain.bounds.y,
            "{:?} {:?}",
            plain.bounds,
            bent.bounds
        );
        assert_eq!(bent.bounds.x, plain.bounds.x);
        let mut on_path = t.clone();
        on_path.warp = None;
        on_path.frame = TextFrame::Path {
            path: crate::vector::Geometry::Ellipse {
                x: 0.0,
                y: 0.0,
                w: 300.0,
                h: 300.0,
            }
            .to_path(),
            offset: 0.0,
        };
        let p = draw(&on_path, Depth::U8, big(), &|c| c);
        assert!(ink(&p.pixels) > ink(&plain.pixels) * 0.5);
        let mut gone = TextLayer::point("Hi", 0.0, 40.0, 30.0);
        gone.font.family = "No Such Family Anywhere".into();
        assert!(draw(&gone, Depth::U8, big(), &|c| c).missing_font);
    }

    #[test]
    fn features_and_variations_are_accepted() {
        if !have_fonts() {
            return;
        }
        let mut t = TextLayer::point("office affine", 0.0, 40.0, 30.0);
        t.features.insert("liga".into(), 0);
        t.variations.insert("wght".into(), 700.0);
        t.features.insert("bad tag".into(), 1);
        let d = draw(&t, Depth::U8, big(), &|c| c);
        assert!(ink(&d.pixels) > 0.0);
    }

    #[test]
    fn layout_gives_a_caret_for_every_position() {
        if !have_fonts() {
            return;
        }
        let t = TextLayer::point("Hi there\nok", 10.0, 50.0, 30.0);
        let l = layout(&t);
        assert_eq!(l.lines.len(), 2);
        let (a, b) = (&l.lines[0], &l.lines[1]);
        assert_eq!((a.start, a.end), (0, 8));
        assert_eq!((b.start, b.end), (9, 11));
        assert_eq!(a.carets.len(), 9);
        assert_eq!(b.carets.len(), 3);
        // carets move right along the line and start at the baseline point
        assert!((a.carets[0][0] - 10.0).abs() < 0.5);
        assert!(a.carets.windows(2).all(|w| w[1][0] >= w[0][0]));
        // the caret spans from below the baseline to above it, and the second line is lower
        assert!(a.carets[0][1] > 50.0 && a.carets[0][3] < 50.0);
        assert!(b.carets[0][1] > a.carets[0][1] + 20.0);
        // an empty layer still has somewhere to put the caret
        let e = layout(&TextLayer::point("", 5.0, 5.0, 20.0));
        assert_eq!(e.lines.len(), 1);
        assert_eq!(e.lines[0].carets.len(), 1);
    }

    #[test]
    fn layout_follows_wrapping_utf16_and_paths() {
        if !have_fonts() {
            return;
        }
        let mut t = TextLayer::point("one two three four", 0.0, 0.0, 20.0);
        t.frame = TextFrame::Box {
            x: 0.0,
            y: 0.0,
            w: 70.0,
            h: 400.0,
        };
        let l = layout(&t);
        assert!(l.lines.len() > 1);
        // wrapped lines meet: one ends where the next starts, and they cover the text
        for w in l.lines.windows(2) {
            assert_eq!(w[0].end, w[1].start);
        }
        assert_eq!(l.lines.last().map(|x| x.end), Some(18));
        // an emoji is two utf-16 units and gets two carets that stand together
        let u = layout(&TextLayer::point("a\u{1F600}b", 0.0, 40.0, 20.0));
        assert_eq!(u.lines[0].end, 4);
        assert_eq!(u.lines[0].carets[1], u.lines[0].carets[2]);
        let mut p = TextLayer::point("round", 0.0, 0.0, 20.0);
        p.frame = TextFrame::Path {
            path: crate::vector::Geometry::Ellipse {
                x: 0.0,
                y: 0.0,
                w: 200.0,
                h: 200.0,
            }
            .to_path(),
            offset: 0.0,
        };
        let pl = layout(&p);
        assert_eq!(pl.lines.len(), 1);
        assert_eq!(pl.lines[0].carets.len(), 6);
    }

    #[test]
    fn indents_and_paragraph_spacing_move_lines() {
        if !have_fonts() {
            return;
        }
        let mut t = TextLayer::point("first\nsecond", 0.0, 40.0, 20.0);
        let plain = layout(&t);
        t.paragraph = Paragraph {
            indent_left: 15.0,
            indent_first: 10.0,
            space_before: 12.0,
            ..Default::default()
        };
        let moved = layout(&t);
        let x = |l: &TextLayout, i: usize| l.lines[i].carets[0][0];
        let y = |l: &TextLayout, i: usize| l.lines[i].carets[0][1];
        assert!((x(&moved, 0) - x(&plain, 0) - 25.0).abs() < 0.5);
        assert!((x(&moved, 1) - x(&plain, 1) - 25.0).abs() < 0.5);
        assert!((y(&moved, 1) - y(&plain, 1) - 12.0).abs() < 0.5);
        assert!((y(&moved, 0) - y(&plain, 0)).abs() < 0.01);
        // the drawing moves with the carets
        let d = draw(&t, Depth::U8, big(), &|c| c);
        assert!(d.bounds.x >= 24, "{:?}", d.bounds);
    }
}
