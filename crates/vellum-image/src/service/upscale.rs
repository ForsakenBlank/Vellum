//! upscaling with ai: the open picture, as one undoable step, or a batch of files in a
//! quick tool session.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vellum_ai::{PhotoRepair, UpscaleModel};
use vellum_core::files::display_name;
use vellum_core::jobs::{JobContext, JobError, JobId, JobSpec};
use vellum_export::ToolResult;
use vellum_gpu::BlendMode;

use super::ImageService;
use crate::commands::Edit;
use crate::document::{Content, ImageDocument, Layer};
use crate::export::{ExportFormat, ExportOptions};
use crate::flatten;
use crate::upscale::{self, Upscale};

pub const UPSCALE_TOOL: &str = "upscale";

/// the options of an upscale session
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct BatchUpscaleOptions {
    /// 2 or 4
    pub by: u32,
    pub model: UpscaleModel,
    /// none for the same as each file, or png where that cannot be written
    pub format: Option<ExportFormat>,
    /// 1 to 100, for jpeg, webp and avif
    pub quality: u8,
}

impl Default for BatchUpscaleOptions {
    fn default() -> Self {
        Self {
            by: 2,
            model: UpscaleModel::Fast,
            format: None,
            quality: 92,
        }
    }
}

/// the format a file is in, as far as vellum can write it
fn format_of(path: &Path) -> ExportFormat {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase());
    match ext.as_deref() {
        Some("jpg" | "jpeg" | "jfif") => ExportFormat::Jpeg,
        Some("webp") => ExportFormat::Webp,
        Some("avif") => ExportFormat::Avif,
        _ => ExportFormat::Png,
    }
}

impl ImageService {
    /// makes the open picture two or four times bigger, in a job
    pub fn upscale(&self, id: &str, by: u32, model: UpscaleModel) -> Result<JobId, String> {
        let doc = self.read(id, ImageDocument::clone)?;
        if doc.loading.is_some() {
            return Err("The picture is still opening.".into());
        }
        // refuse what cannot work now, rather than after a download
        let models = self.photo_repair()?;
        upscale::check(&doc, by)?;
        let title = "Upscale";
        let spec = if models.on_gpu() {
            JobSpec::gpu(title)
        } else {
            JobSpec::cpu(title)
        };
        let me = self.clone();
        let id = id.to_owned();
        Ok(self.app().jobs.submit(
            spec.owned_by(id.clone()).about(doc.title.clone()),
            move |ctx: &JobContext| -> Result<serde_json::Value, JobError> {
                ctx.checkpoint()?;
                let drawn = upscale::redraw(&doc, by, model, models.as_ref(), ctx)?;
                ctx.checkpoint()?;
                ctx.set_message("Putting it together");
                let edit = Upscale {
                    by,
                    model,
                    drawn: Some(drawn),
                };
                me.run_ahead(&id, edit).map_err(JobError::fatal)?;
                Ok(serde_json::json!({ "width": doc.width * by, "height": doc.height * by }))
            },
        ))
    }

    /// upscales every file in a quick tool session, one job per file
    pub fn run_batch_upscale(&self, id: &str) -> Result<Vec<JobId>, String> {
        let (options, files): (BatchUpscaleOptions, _) = self.batch_session(id, UPSCALE_TOOL)?;
        let models = self.photo_repair()?;
        Ok(files
            .into_iter()
            .map(|input| {
                let input = PathBuf::from(input);
                let (me, options, models) = (self.clone(), options.clone(), models.clone());
                // the graphics card queue runs one job at a time. each file can take
                // gigabytes, so they take turns even when the model runs on the processor.
                let spec = JobSpec::gpu(format!("Upscale {}", display_name(&input)))
                    .owned_by(id)
                    .about(input.display().to_string());
                self.app().jobs.submit(spec, move |ctx: &JobContext| {
                    let result = me.upscale_file(&input, &options, &models, ctx)?;
                    Ok(serde_json::to_value(result)?)
                })
            })
            .collect())
    }

    fn upscale_file(
        &self,
        input: &Path,
        options: &BatchUpscaleOptions,
        models: &Arc<dyn PhotoRepair>,
        ctx: &JobContext,
    ) -> Result<ToolResult, JobError> {
        ctx.checkpoint()?;
        ctx.set_message("Reading the photo");
        let mut doc = self.load(input).map_err(JobError::fatal)?;
        flat(&mut doc).map_err(JobError::fatal)?;
        upscale::check(&doc, options.by).map_err(JobError::fatal)?;
        let drawn = upscale::redraw(&doc, options.by, options.model, models.as_ref(), ctx)?;
        ctx.checkpoint()?;
        Upscale {
            by: options.by,
            model: options.model,
            drawn: Some(drawn),
        }
        .run(&mut doc)
        .map_err(JobError::fatal)?;

        ctx.set_message("Saving");
        let export = ExportOptions {
            format: options.format.unwrap_or_else(|| format_of(input)),
            quality: options.quality.clamp(1, 100),
            ..ExportOptions::default()
        };
        let output = self.batch_output(input, &format!("{}x", options.by), &export)?;
        let mut result = self.export_doc(&doc, output.path(), &export, ctx)?;
        result.source = input.display().to_string();
        result.source_bytes = std::fs::metadata(input).ok().map(|m| m.len());
        result.changes = vec![format!("{} by {} pixels", doc.width, doc.height)];
        Ok(result)
    }
}

/// a layered file is upscaled as it looks, merged into one layer, so the model runs once
fn flat(doc: &mut ImageDocument) -> Result<(), String> {
    let plain = |l: &Layer| {
        matches!(l.content, Content::Pixels(_))
            && l.visible
            && l.opacity == 1.0
            && l.fill == 1.0
            && l.blend == BlendMode::Normal
            && l.mask.is_none()
            && l.vector_mask.is_none()
            && l.style.is_none()
    };
    if matches!(doc.layers.as_slice(), [only] if plain(only)) {
        return Ok(());
    }
    let merged = flatten::merged(doc, doc.canvas(), doc.depth)?;
    let id = doc.new_id();
    doc.layers = vec![Layer::pixels(id, "Background", merged)];
    doc.active = Some(id);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_gets_the_same_defaults() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../ui/src/bindings/upscaleDefaults.json");
        let mut text = serde_json::to_string_pretty(&BatchUpscaleOptions::default()).unwrap();
        text.push('\n');
        if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
            std::fs::write(&path, text).unwrap();
        }
    }

    #[test]
    fn files_keep_their_format_where_vellum_can_write_it() {
        assert_eq!(format_of(Path::new("a/photo.JPG")), ExportFormat::Jpeg);
        assert_eq!(format_of(Path::new("b.webp")), ExportFormat::Webp);
        assert_eq!(format_of(Path::new("c.heic")), ExportFormat::Png);
        assert_eq!(format_of(Path::new("none")), ExportFormat::Png);
    }
}
