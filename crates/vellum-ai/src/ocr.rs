//! reading the text in a picture, with pp-ocr: one model finds the lines, then another
//! reads them one at a time. the maths between the two (boxes around what the finder
//! marks, straightening each line, turning the reader's answer into letters and putting
//! the lines in reading order) is here.

use std::path::Path;

use ort::session::Session;
use ort::value::Tensor;
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vellum_core::JobError;
use vellum_core::jobs::JobContext;

use crate::error::AiError;
use crate::fallback::{Attempt, Tiling};
use crate::provider::Device;
use crate::registry::{self, Task};
use crate::service::AiService;
use crate::tensor::to_planar;
use crate::vision::{self, DrawAt};

/// the longest side the finder looks at. small print in a big photo needs the room.
const LONG: u32 = 1600;
/// the finder takes sides that divide by this
const STEP: u32 = 32;
/// how much of a text line a cell has to be, to count
const MARKED: f32 = 0.3;
/// how sure the finder has to be about a whole box
const SURE_BOX: f32 = 0.6;
/// the finder marks the middle of each line, so its boxes are grown by this much
const GROW: f32 = 1.6;
/// lines are read at this height
const LINE: u32 = 48;
/// the longest line read in one go
const WIDEST: u32 = 2400;
/// lines the reader is less sure of than this are left out
const SURE_LINE: f32 = 0.5;
/// more lines than this in one picture take too long
const MOST_LINES: usize = 1000;

/// which alphabet to read
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum OcrLanguage {
    #[default]
    English,
    /// french, german, spanish and other languages in latin letters
    Latin,
}

impl OcrLanguage {
    /// the registry id of the reader
    pub fn model(self) -> &'static str {
        match self {
            Self::English => "ppocr-v5-english",
            Self::Latin => "ppocr-v5-latin",
        }
    }
}

/// a point of the picture, in its pixels: straight srgb, 0 to 1
pub type SampleAt<'a> = &'a (dyn Fn(f32, f32) -> [f32; 3] + Sync);

/// a box around one line of text, which may be turned
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineBox {
    pub centre: [f32; 2],
    /// the direction the line reads in, one long
    pub along: [f32; 2],
    pub width: f32,
    pub height: f32,
}

/// one line that was read
#[derive(Debug, Clone, PartialEq)]
pub struct TextLine {
    pub text: String,
    pub at: LineBox,
    /// how sure the reader is, 0 to 1
    pub score: f32,
}

/// something that can read text. the app uses [`AiService`]; tests use one that answers
/// without a model.
pub trait TextReader: Send + Sync {
    /// the lines of text in a `size` picture, in reading order. `draw` hands the whole
    /// picture to the finder and `at` hands single points to the reader.
    fn read_text(
        &self,
        language: OcrLanguage,
        size: (u32, u32),
        draw: DrawAt,
        at: SampleAt,
        ctx: &JobContext,
    ) -> Result<Vec<TextLine>, JobError>;

    /// true if the work happens on a graphics card, so the job waits in the right queue
    fn on_gpu(&self) -> bool {
        false
    }
}

/// the size the finder is given: no larger than the picture, sides that divide by 32
fn finder_size((w, h): (u32, u32)) -> (u32, u32) {
    let k = (LONG as f32 / w.max(h).max(1) as f32).min(1.0);
    let side = |v: u32| (((v as f32 * k) / STEP as f32).round() as u32).max(1) * STEP;
    (side(w), side(h))
}

fn cross(o: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

/// the outline of a cloud of points
fn hull(mut points: Vec<[f32; 2]>) -> Vec<[f32; 2]> {
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    points.dedup();
    if points.len() < 3 {
        return points;
    }
    let half = |it: &mut dyn Iterator<Item = [f32; 2]>| {
        let mut out: Vec<[f32; 2]> = Vec::new();
        for p in it {
            while out.len() > 1 && cross(out[out.len() - 2], out[out.len() - 1], p) <= 0.0 {
                out.pop();
            }
            out.push(p);
        }
        out.pop();
        out
    };
    let mut lower = half(&mut points.iter().copied());
    lower.extend(half(&mut points.iter().rev().copied()));
    lower
}

/// the smallest box, turned any way, around the outline of some points. its `along` points
/// rightwards, within half a right angle of level.
fn smallest_box(points: &[[f32; 2]]) -> Option<LineBox> {
    let mut best: Option<(f32, LineBox)> = None;
    for (i, a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = dx.hypot(dy);
        if len <= 0.0 {
            continue;
        }
        // turn the side's direction by quarter turns until it points right
        let mut u = [dx / len, dy / len];
        while !(u[0] > 0.0 && -u[0] <= u[1] && u[1] < u[0]) {
            u = [u[1], -u[0]];
        }
        let v = [-u[1], u[0]];
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for p in points {
            for (k, axis) in [u, v].iter().enumerate() {
                let d = p[0] * axis[0] + p[1] * axis[1];
                lo[k] = lo[k].min(d);
                hi[k] = hi[k].max(d);
            }
        }
        let (w, h) = (hi[0] - lo[0], hi[1] - lo[1]);
        if best.as_ref().is_none_or(|(area, _)| w * h < *area) {
            let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
            let centre = [u[0] * mid[0] + v[0] * mid[1], u[1] * mid[0] + v[1] * mid[1]];
            let found = LineBox {
                centre,
                along: u,
                width: w,
                height: h,
            };
            best = Some((w * h, found));
        }
    }
    best.map(|(_, b)| b)
}

/// a box grown the way pp-ocr grows what its finder marks: all round, by the box's area
/// over its outline
fn grown(mut b: LineBox) -> LineBox {
    let around = 2.0 * (b.width + b.height);
    if around > 0.0 {
        let by = b.width * b.height * GROW / around;
        b.width += 2.0 * by;
        b.height += 2.0 * by;
    }
    b
}

/// a box that stands upright holds text that reads up the page, like a book's spine
fn turned(b: LineBox) -> LineBox {
    if b.height < b.width * 1.5 {
        return b;
    }
    LineBox {
        along: [b.along[1], -b.along[0]],
        width: b.height,
        height: b.width,
        ..b
    }
}

/// boxes around the patches the finder marked, in the finder's own cells
fn boxes(marks: &[f32], w: usize, h: usize) -> Vec<LineBox> {
    let mut seen = vec![false; w * h];
    let mut found = Vec::new();
    let mut stack = Vec::new();
    for start in 0..w * h {
        if seen[start] || marks[start] <= MARKED {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        let (mut corners, mut sum, mut count) = (Vec::new(), 0.0, 0usize);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            sum += marks[i];
            count += 1;
            let mut edge = x == 0 || y == 0 || x + 1 == w || y + 1 == h;
            for ny in y.saturating_sub(1)..(y + 2).min(h) {
                for nx in x.saturating_sub(1)..(x + 2).min(w) {
                    let j = ny * w + nx;
                    if marks[j] <= MARKED {
                        edge = true;
                    } else if !seen[j] {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
            // only the cells on the rim can shape the outline
            if edge {
                let (x, y) = (x as f32, y as f32);
                corners.extend([[x, y], [x + 1.0, y], [x, y + 1.0], [x + 1.0, y + 1.0]]);
            }
        }
        if sum / (count as f32) < SURE_BOX {
            continue;
        }
        let Some(b) = smallest_box(&hull(corners)) else {
            continue;
        };
        if b.width.min(b.height) >= 3.0 {
            found.push(turned(grown(b)));
        }
    }
    found
}

/// the line in a box, straightened and `LINE` pixels high
fn straighten(b: &LineBox, at: SampleAt) -> (Vec<f32>, u32) {
    let shape = b.width / b.height.max(1.0);
    let w = ((LINE as f32 * shape).round() as u32).clamp(16, WIDEST);
    let step = [b.width / w as f32, b.height / LINE as f32];
    // a big line is averaged from several points, so thin strokes do not drop out
    let n = (step[1].ceil() as u32).clamp(1, 4);
    let down = [-b.along[1], b.along[0]];
    let mut out = Vec::with_capacity((w * LINE * 3) as usize);
    for y in 0..LINE {
        for x in 0..w {
            let mut sum = [0.0; 3];
            for j in 0..n {
                for i in 0..n {
                    let part = |k: u32| (k as f32 + 0.5) / n as f32;
                    let u = (x as f32 + part(i)) * step[0] - b.width / 2.0;
                    let v = (y as f32 + part(j)) * step[1] - b.height / 2.0;
                    let c = at(
                        b.centre[0] + b.along[0] * u + down[0] * v,
                        b.centre[1] + b.along[1] * u + down[1] * v,
                    );
                    for k in 0..3 {
                        sum[k] += c[k];
                    }
                }
            }
            out.extend(sum.map(|v| v / (n * n) as f32));
        }
    }
    (out, w)
}

/// turns the reader's answer, one row of chances per step along the line, into letters.
/// choice 0 is "nothing here", then the letters in `alphabet`, then a space.
fn decode(chances: &[f32], alphabet: &[&str]) -> (String, f32) {
    let choices = alphabet.len() + 2;
    let mut text = String::new();
    let (mut sum, mut count, mut last) = (0.0, 0usize, 0);
    for step in chances.chunks_exact(choices) {
        let (best, chance) =
            step.iter().enumerate().fold(
                (0, f32::MIN),
                |top, (i, &c)| {
                    if c > top.1 { (i, c) } else { top }
                },
            );
        if best != 0 && best != last {
            text.push_str(alphabet.get(best - 1).copied().unwrap_or(" "));
            sum += chance;
            count += 1;
        }
        last = best;
    }
    let score = if count > 0 { sum / count as f32 } else { 0.0 };
    (text.trim().to_owned(), score)
}

/// puts lines in the order a person reads them: top to bottom, and left to right among
/// those that sit side by side. each row holds the lines of one height on the page.
pub fn reading_order(mut lines: Vec<TextLine>) -> Vec<Vec<TextLine>> {
    lines.sort_by(|a, b| a.at.centre[1].total_cmp(&b.at.centre[1]));
    let mut rows: Vec<Vec<TextLine>> = Vec::new();
    for line in lines {
        let beside = rows.last().and_then(|r| r.last()).is_some_and(|other| {
            let apart = (line.at.centre[1] - other.at.centre[1]).abs();
            apart < line.at.height.min(other.at.height) / 2.0
        });
        match rows.last_mut().filter(|_| beside) {
            Some(row) => row.push(line),
            None => rows.push(vec![line]),
        }
    }
    for row in &mut rows {
        row.sort_by(|a, b| a.at.centre[0].total_cmp(&b.at.centre[0]));
    }
    rows
}

/// the whole text, one row of the page to a line
pub fn as_text(rows: &[Vec<TextLine>]) -> String {
    let row = |r: &Vec<TextLine>| {
        r.iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    };
    rows.iter().map(row).collect::<Vec<_>>().join("\n")
}

/// pp-ocr was trained on blue, green, red
fn swap_red_and_blue(pixels: &mut [f32]) {
    for p in pixels.as_chunks_mut::<3>().0 {
        p.swap(0, 2);
    }
}

fn tensor(pixels: &[f32], w: u32, h: u32) -> Result<Tensor<f32>, AiError> {
    let planes = to_planar(pixels, w as usize, h as usize, 3);
    Tensor::from_array(([1usize, 3, h as usize, w as usize], planes))
        .map_err(|e| AiError::Inference(e.to_string()))
}

fn answer(
    session: &mut Session,
    device: Device,
    input: Tensor<f32>,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Vec<f32>, AiError> {
    vision::run(session, ort::inputs![input], device, cancelled, |out| {
        let (_, data) = out[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| AiError::Inference(e.to_string()))?;
        Ok(data.to_vec())
    })
}

/// the two models of one read
struct Readers<'a> {
    finder: &'a Path,
    reader: &'a Path,
    alphabet: &'a [&'a str],
}

impl AiService {
    fn read_lines(
        &self,
        models: &Readers,
        device: Device,
        size: (u32, u32),
        draw: DrawAt,
        at: SampleAt,
        ctx: &JobContext,
    ) -> Result<Vec<TextLine>, AiError> {
        let cancelled = || ctx.is_cancelled();
        ctx.set_message("Finding the text");
        let (w, h) = finder_size(size);
        let found = {
            let mut session = self.runtime().session(models.finder, device)?;
            let mut pixels = draw(w, h);
            swap_red_and_blue(&mut pixels);
            vision::normalise(&mut pixels);
            let marks = answer(&mut session, device, tensor(&pixels, w, h)?, &cancelled)?;
            if marks.len() != (w * h) as usize {
                return Err(unexpected("text finder"));
            }
            boxes(&marks, w as usize, h as usize)
        };
        // from the finder's cells back to the picture's pixels
        let (kx, ky) = (size.0 as f32 / w as f32, size.1 as f32 / h as f32);
        let found: Vec<LineBox> = found
            .iter()
            .take(MOST_LINES)
            .map(|b| {
                let along = [b.along[0] * kx, b.along[1] * ky];
                let long = along[0].hypot(along[1]);
                let across = (b.along[1] * kx).hypot(b.along[0] * ky);
                LineBox {
                    centre: [b.centre[0] * kx, b.centre[1] * ky],
                    along: [along[0] / long, along[1] / long],
                    width: b.width * long,
                    height: b.height * across,
                }
            })
            .collect();
        if found.is_empty() {
            return Ok(Vec::new());
        }
        let mut session = self.runtime().session(models.reader, device)?;
        let mut lines = Vec::new();
        for (i, b) in found.iter().enumerate() {
            // this also holds the work while the job is paused
            if ctx.checkpoint().is_err() {
                return Err(AiError::Cancelled);
            }
            ctx.set_progress(i as f32 / found.len() as f32);
            ctx.set_message(format!("Line {} of {}", i + 1, found.len()));
            let (mut pixels, width) = straighten(b, at);
            swap_red_and_blue(&mut pixels);
            pixels.iter_mut().for_each(|v| *v = *v * 2.0 - 1.0);
            let input = tensor(&pixels, width, LINE)?;
            let chances = answer(&mut session, device, input, &cancelled)?;
            if chances.len() % (models.alphabet.len() + 2) != 0 {
                return Err(unexpected("text reader"));
            }
            let (text, score) = decode(&chances, models.alphabet);
            if score >= SURE_LINE && !text.is_empty() {
                lines.push(TextLine {
                    text,
                    at: *b,
                    score,
                });
            }
        }
        Ok(lines)
    }
}

fn unexpected(what: &str) -> AiError {
    AiError::Inference(format!(
        "the {what} model answered with something unexpected"
    ))
}

impl TextReader for AiService {
    fn read_text(
        &self,
        language: OcrLanguage,
        size: (u32, u32),
        draw: DrawAt,
        at: SampleAt,
        ctx: &JobContext,
    ) -> Result<Vec<TextLine>, JobError> {
        if !self.runtime().is_loaded() {
            return Err(AiError::RuntimeMissing.into());
        }
        let finder = registry::default_for(Task::FindText)
            .ok_or_else(|| AiError::UnknownModel("text finder".into()))?;
        let reader = registry::find(language.model())
            .ok_or_else(|| AiError::UnknownModel(language.model().into()))?;
        let finder = self.wait_for_model(finder.id, ctx)?;
        let graph = self.wait_for_model(reader.id, ctx)?;
        ctx.checkpoint()?;
        let letters = std::fs::read_to_string(graph.with_file_name("dict.txt"))
            .map_err(|e| JobError::fatal(format!("The list of letters could not be read: {e}")))?;
        let alphabet: Vec<&str> = letters.lines().collect();
        let models = Readers {
            finder: &finder,
            reader: &graph,
            alphabet: &alphabet,
        };
        let (lines, fallback) = self.run_with_fallback(
            "Read text",
            size.0,
            size.1,
            Tiling::Never,
            |attempt: &Attempt| self.read_lines(&models, attempt.device(), size, draw, at, ctx),
        )?;
        if let Some(message) = fallback.message {
            ctx.set_message(message);
        }
        Ok(lines)
    }

    fn on_gpu(&self) -> bool {
        self.runtime().choose(self.provider()).device.is_gpu()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// marks a rectangle turned by `degrees` around (`cx`, `cy`)
    fn mark(marks: &mut [f32], w: usize, [cx, cy, bw, bh, degrees]: [f32; 5]) {
        let (s, c) = degrees.to_radians().sin_cos();
        for (i, m) in marks.iter_mut().enumerate() {
            let (dx, dy) = ((i % w) as f32 + 0.5 - cx, (i / w) as f32 + 0.5 - cy);
            if (dx * c + dy * s).abs() <= bw / 2.0 && (dy * c - dx * s).abs() <= bh / 2.0 {
                *m = 0.9;
            }
        }
    }

    #[test]
    fn a_level_patch_gets_a_grown_level_box() {
        let mut marks = vec![0.0; 100 * 100];
        mark(&mut marks, 100, [50.0, 40.0, 60.0, 10.0, 0.0]);
        let [b] = boxes(&marks, 100, 100)[..] else {
            panic!("one box")
        };
        assert_eq!(b.along, [1.0, 0.0]);
        assert_eq!(b.centre, [50.0, 40.0]);
        // 60 by 10 grows by 600 * 1.6 / 140 on every side
        let by = 600.0 * GROW / 140.0;
        assert!((b.width - 60.0 - 2.0 * by).abs() < 0.01);
        assert!((b.height - 10.0 - 2.0 * by).abs() < 0.01);
    }

    #[test]
    fn a_turned_patch_gets_a_turned_box() {
        let mut marks = vec![0.0; 200 * 200];
        mark(&mut marks, 200, [100.0, 100.0, 120.0, 16.0, 20.0]);
        let [b] = boxes(&marks, 200, 200)[..] else {
            panic!("one box")
        };
        let angle = b.along[1].atan2(b.along[0]).to_degrees();
        assert!((angle - 20.0).abs() < 2.0, "{angle}");
        assert!(b.width > 120.0 && b.height < 60.0);
    }

    #[test]
    fn faint_and_tiny_patches_are_dropped() {
        let mut marks = vec![0.0; 50 * 50];
        marks[1275] = 0.95;
        mark(&mut marks, 50, [10.0, 10.0, 12.0, 6.0, 0.0]);
        marks.iter_mut().for_each(|v| *v = v.min(0.5));
        assert!(boxes(&marks, 50, 50).is_empty());
    }

    #[test]
    fn a_box_standing_up_reads_up_the_page() {
        let b = turned(LineBox {
            centre: [5.0, 5.0],
            along: [1.0, 0.0],
            width: 10.0,
            height: 80.0,
        });
        assert_eq!((b.along, b.width, b.height), ([0.0, -1.0], 80.0, 10.0));
    }

    #[test]
    fn letters_repeat_only_across_a_gap() {
        let alphabet = ["a", "b"];
        // nothing, a, a, nothing, a, b, space, b
        let steps = [0, 1, 1, 0, 1, 2, 3, 2];
        let chances: Vec<f32> = steps
            .iter()
            .flat_map(|&s| (0..4).map(move |i| if i == s { 0.9 } else { 0.01 }))
            .collect();
        let (text, score) = decode(&chances, &alphabet);
        assert_eq!(text, "aab b");
        assert!((score - 0.9).abs() < 1e-6);
        assert_eq!(decode(&[], &alphabet), (String::new(), 0.0));
    }

    #[test]
    fn lines_side_by_side_read_as_one_row() {
        let line = |text: &str, x: f32, y: f32| TextLine {
            text: text.into(),
            at: LineBox {
                centre: [x, y],
                along: [1.0, 0.0],
                width: 40.0,
                height: 20.0,
            },
            score: 1.0,
        };
        let rows = reading_order(vec![
            line("below", 50.0, 90.0),
            line("world", 120.0, 14.0),
            line("hello", 30.0, 10.0),
        ]);
        assert_eq!(as_text(&rows), "hello world\nbelow");
    }

    #[test]
    fn a_line_is_sampled_along_its_box() {
        let b = LineBox {
            centre: [50.0, 20.0],
            along: [1.0, 0.0],
            width: 96.0,
            height: 24.0,
        };
        // red says how far across a point is
        let (pixels, w) = straighten(&b, &|x, y| [x / 100.0, y / 100.0, 0.0]);
        assert_eq!(w, 192);
        assert!((pixels[0] - (2.0 + 0.25) / 100.0).abs() < 1e-4);
        assert!((pixels[1] - (8.0 + 0.25) / 100.0).abs() < 1e-4);
    }
}
