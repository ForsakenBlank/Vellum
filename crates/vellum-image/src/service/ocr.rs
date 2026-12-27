//! reading the text in a picture, or in the selected part of it, as a job. nothing in the
//! document changes: the words come back as the job's result for the window to show.

use std::sync::Arc;

use vellum_ai::ocr::{as_text, reading_order};
use vellum_ai::{OcrLanguage, TextLine, TextReader};
use vellum_core::jobs::{JobContext, JobError, JobId, JobSpec};
use vellum_gpu::IRect;

use super::ImageService;
use super::repair::AI_OFF;
use crate::ai_select::seen_in;
use crate::cutout;
use crate::document::ImageDocument;
use crate::raster::Raster;
use crate::selection::ColorBuf;

/// read a little past the selection, so letters on its edge are whole
const MARGIN: i32 = 8;

impl ImageService {
    /// gives the service the models that read text. without them that tool says that the
    /// ai tools are off.
    pub fn set_text_reader(&self, reader: Arc<dyn TextReader>) {
        *self.inner.reader.lock() = Some(reader);
    }

    /// reads the text of the picture as it shows, inside the selection when there is one,
    /// in a job
    pub fn read_text(&self, id: &str, language: OcrLanguage) -> Result<JobId, String> {
        let doc = self.read(id, ImageDocument::clone)?;
        if doc.loading.is_some() {
            return Err("The picture is still opening.".into());
        }
        let reader = self.inner.reader.lock().clone().ok_or(AI_OFF)?;
        let spec = if reader.on_gpu() {
            JobSpec::gpu("Read text")
        } else {
            JobSpec::cpu("Read text")
        };
        let id = id.to_owned();
        Ok(self.app().jobs.submit(
            spec.owned_by(id),
            move |ctx: &JobContext| -> Result<serde_json::Value, JobError> {
                ctx.checkpoint()?;
                ctx.set_message("Reading the picture");
                let lines = lines_of(&doc, language, reader.as_ref(), ctx)?;
                let count = lines.len();
                let text = as_text(&reading_order(lines));
                Ok(serde_json::json!({ "text": text, "lines": count, "quiet": true }))
            },
        ))
    }
}

/// the part of the canvas to read
fn area(doc: &ImageDocument) -> Result<IRect, JobError> {
    let canvas = doc.canvas();
    let Some(selection) = doc.selection.as_ref().filter(|_| !doc.quick_mask) else {
        return Ok(canvas);
    };
    let inside = selection.content_bounds();
    if inside.is_empty() {
        return Err(JobError::fatal("The selection is empty."));
    }
    let area = inside.expand(MARGIN).intersect(&canvas);
    if area.is_empty() {
        return Err(JobError::fatal("The selection is outside the picture."));
    }
    Ok(area)
}

/// the lines read, leaving out any whose middle is not selected
fn lines_of(
    doc: &ImageDocument,
    language: OcrLanguage,
    reader: &dyn TextReader,
    ctx: &JobContext,
) -> Result<Vec<TextLine>, JobError> {
    let rect = area(doc)?;
    let pic = seen_in(doc, rect).map_err(JobError::fatal)?;
    let mut lines = reader.read_text(
        language,
        (rect.w, rect.h),
        &|w, h| cutout::draw_at(&pic, w, h),
        &|x, y| point(&pic, x, y),
        ctx,
    )?;
    if let Some(selection) = doc.selection.as_ref().filter(|_| !doc.quick_mask) {
        lines.retain(|l| selected(selection, rect, l.at.centre));
    }
    Ok(lines)
}

fn selected(selection: &Raster, rect: IRect, [x, y]: [f32; 2]) -> bool {
    let (x, y) = (rect.x + x as i32, rect.y + y as i32);
    selection.get(x, y, 0) > 0.5
}

/// the picture at a point of `pic`, blended between pixels, see through parts white
fn point(pic: &ColorBuf, x: f32, y: f32) -> [f32; 3] {
    let r = pic.rect;
    let (fx, fy) = (x - 0.5, y - 0.5);
    let (tx, ty) = (fx - fx.floor(), fy - fy.floor());
    let get = |dx: i32, dy: i32| {
        let px = (fx.floor() as i32 + dx).clamp(0, r.w as i32 - 1);
        let py = (fy.floor() as i32 + dy).clamp(0, r.h as i32 - 1);
        let c = pic.get(r.x + px, r.y + py);
        [0, 1, 2].map(|k| c[k] * c[3] + 1.0 - c[3])
    };
    let (a, b, c, d) = (get(0, 0), get(1, 0), get(0, 1), get(1, 1));
    std::array::from_fn(|k| {
        let top = a[k] + (b[k] - a[k]) * tx;
        let low = c[k] + (d[k] - c[k]) * tx;
        top + (low - top) * ty
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use vellum_ai::{DrawAt, LineBox, SampleAt};
    use vellum_core::app::{AppPaths, AppServices};
    use vellum_gpu::IRect;

    use super::*;
    use crate::raster::Depth;

    /// says where it was asked to look, and finds a line at the left and one at the right
    #[derive(Default)]
    struct Fake {
        seen: Mutex<Vec<(u32, u32)>>,
    }

    impl TextReader for Fake {
        fn read_text(
            &self,
            _: OcrLanguage,
            (w, h): (u32, u32),
            draw: DrawAt,
            at: SampleAt,
            _: &JobContext,
        ) -> Result<Vec<TextLine>, JobError> {
            self.seen.lock().unwrap().push((w, h));
            assert_eq!(draw(4, 4).len(), 48);
            assert_eq!(at(0.0, 0.0), [1.0; 3]);
            let line = |text: &str, x: f32| TextLine {
                text: text.into(),
                at: LineBox {
                    centre: [x, h as f32 / 2.0],
                    along: [1.0, 0.0],
                    width: 10.0,
                    height: 8.0,
                },
                score: 1.0,
            };
            Ok(vec![
                line("left", w as f32 * 0.2),
                line("right", w as f32 - 2.0),
            ])
        }
    }

    fn lines(doc: &ImageDocument, reader: &Fake) -> Vec<String> {
        let dir = tempfile::tempdir().unwrap();
        let app = AppServices::start(AppPaths {
            config_dir: dir.path().join("config"),
            data_dir: dir.path().join("data"),
        })
        .unwrap();
        let (send, got) = std::sync::mpsc::channel();
        let doc = doc.clone();
        let reader = Arc::new(Fake {
            seen: Mutex::new(reader.seen.lock().unwrap().clone()),
        });
        let job = app.jobs.submit(
            JobSpec::cpu("Read text"),
            move |ctx: &JobContext| -> Result<serde_json::Value, JobError> {
                let found = lines_of(&doc, OcrLanguage::English, reader.as_ref(), ctx)?;
                let _ = send.send(found);
                Ok(serde_json::Value::Null)
            },
        );
        app.jobs
            .wait(job, std::time::Duration::from_secs(30))
            .unwrap();
        got.recv().unwrap().into_iter().map(|l| l.text).collect()
    }

    fn doc() -> ImageDocument {
        ImageDocument::new("test", 200, 100, Depth::U8, Some([1.0; 4]))
    }

    #[test]
    fn without_a_selection_the_whole_picture_is_read() {
        assert_eq!(lines(&doc(), &Fake::default()), ["left", "right"]);
        assert_eq!(area(&doc()).unwrap(), IRect::of_size(200, 100));
    }

    #[test]
    fn a_selection_keeps_only_the_lines_in_it() {
        let mut d = doc();
        let mut mask = Raster::gray(Depth::U8, 0.0);
        mask.write(IRect::new(0, 0, 90, 100), &vec![1.0; 9000]);
        d.selection = Some(mask);
        // the area is the selection and a little around it
        assert_eq!(area(&d).unwrap(), IRect::new(0, 0, 98, 100));
        assert_eq!(lines(&d, &Fake::default()), ["left"]);
    }
}
