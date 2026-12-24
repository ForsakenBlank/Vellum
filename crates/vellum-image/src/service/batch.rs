//! batch remove background: the files of a quick tool session, one job each. a job cuts a
//! photo out as the editor would, exports it, and keeps the layers in a project under the
//! app's data folder so its mask can be fixed in the editor afterwards.

use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vellum_ai::{CutoutQuality, SubjectFinder};
use vellum_core::app::SaveOutcome;
use vellum_core::documents::{DocumentInfo, DocumentMeta};
use vellum_core::files::{FileKind, Workspace, display_name};
use vellum_core::jobs::{JobContext, JobError, JobId, JobSpec, JobState};
use vellum_core::notifications::{NewNotification, NotificationLevel};
use vellum_export::{ToolResult, naming};

use super::{ImageService, failed};
use crate::commands::Edit;
use crate::cutout::{
    self, CutoutBackground, CutoutSettings, Found, RemoveBackground, SetCutout, content_stamp,
};
use crate::document::{ImageDocument, Layer, new_uid};
use crate::export::{ExportFormat, ExportOptions};
use crate::{flatten, format};

pub const REMOVE_BACKGROUND_TOOL: &str = "remove_background";

/// the options of a batch remove background session
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct BatchCutoutOptions {
    pub model: CutoutQuality,
    pub background: CutoutBackground,
    pub format: ExportFormat,
    /// 1 to 100, for jpeg, webp and avif
    pub quality: u8,
}

impl Default for BatchCutoutOptions {
    fn default() -> Self {
        Self {
            model: CutoutQuality::Best,
            background: CutoutBackground::Transparent,
            format: ExportFormat::Png,
            quality: 90,
        }
    }
}

impl BatchCutoutOptions {
    fn export(&self) -> ExportOptions {
        ExportOptions {
            format: self.format,
            quality: self.quality.clamp(1, 100),
            ..ExportOptions::default()
        }
    }
}

/// where the fix of a batch result saves back to
#[derive(Debug, Clone)]
pub(super) struct FixLink {
    result: PathBuf,
    project: PathBuf,
    options: ExportOptions,
}

impl ImageService {
    /// the folder of projects behind batch results. jobs do not outlive the app, so what
    /// is left from an earlier run belongs to nothing and is cleared at start.
    pub(super) fn batch_folder(&self) -> PathBuf {
        self.app().paths.data_dir.join("batch")
    }

    /// removes the background of every file in a quick tool session, one job per file
    pub fn run_batch_cutout(&self, id: &str) -> Result<Vec<JobId>, String> {
        let (options, files): (BatchCutoutOptions, _) =
            self.batch_session(id, REMOVE_BACKGROUND_TOOL)?;
        if let CutoutBackground::Picture { path } = &options.background
            && !Path::new(path).is_file()
        {
            return Err("Pick the picture to put behind the subjects first.".into());
        }
        let finder = self
            .inner
            .finder
            .lock()
            .clone()
            .ok_or("The AI tools are off, so subjects cannot be found. See Settings, AI.")?;
        Ok(files
            .into_iter()
            .map(|input| {
                self.submit_cutout(id, PathBuf::from(input), options.clone(), finder.clone())
            })
            .collect())
    }

    /// the options of a quick tool session that works on photos, and the files to run. a
    /// file already waiting or running is not queued twice.
    pub(super) fn batch_session<O: DeserializeOwned + Default>(
        &self,
        id: &str,
        tool: &str,
    ) -> Result<(O, Vec<String>), String> {
        let doc = self.app().documents.state(id).map_err(failed)?;
        if doc.info.tool.as_deref() != Some(tool) {
            return Err("That document belongs to another tool.".into());
        }
        if doc.info.inputs.is_empty() {
            return Err("Add a photo first. Drop one on the window or use Add files.".into());
        }
        let options = match doc.state.get("options") {
            Some(v) if !v.is_null() => serde_json::from_value(v.clone())
                .map_err(|err| format!("The options could not be read: {err}"))?,
            _ => O::default(),
        };
        let busy: Vec<String> = self
            .app()
            .jobs
            .list()
            .into_iter()
            .filter(|j| j.owner.as_deref() == Some(id) && !j.state.is_finished())
            .filter_map(|j| j.subject)
            .collect();
        let mut files = doc.info.inputs;
        files.retain(|f| !busy.contains(f));
        Ok((options, files))
    }

    fn submit_cutout(
        &self,
        owner: &str,
        input: PathBuf,
        options: BatchCutoutOptions,
        finder: std::sync::Arc<dyn SubjectFinder>,
    ) -> JobId {
        // the graphics card queue runs one job at a time. the model needs gigabytes of
        // memory, so photos take turns even when it runs on the processor.
        let spec = JobSpec::gpu(format!("Remove background from {}", display_name(&input)))
            .owned_by(owner)
            .about(input.display().to_string());
        let me = self.clone();
        self.app().jobs.submit(spec, move |ctx: &JobContext| {
            let result = me.cut_file(&input, &options, finder.as_ref(), ctx)?;
            let mut value = serde_json::to_value(result)?;
            // a fix of this result is saved the same way
            if let Some(v) = value.as_object_mut() {
                v.insert("export".into(), serde_json::to_value(options.export())?);
            }
            Ok(value)
        })
    }

    fn cut_file(
        &self,
        input: &Path,
        options: &BatchCutoutOptions,
        finder: &dyn SubjectFinder,
        ctx: &JobContext,
    ) -> Result<ToolResult, JobError> {
        ctx.checkpoint()?;
        ctx.set_message("Reading the photo");
        let mut doc = self.load(input).map_err(JobError::fatal)?;
        one_layer(&mut doc).map_err(JobError::fatal)?;
        let layer = doc.active.ok_or_else(|| {
            JobError::fatal("This file has no picture in it, so there is nothing to cut out.")
        })?;

        let pic = cutout::picture(&doc, layer).map_err(JobError::fatal)?;
        let stamp = content_stamp(cutout::subject(&doc, layer).map_err(JobError::fatal)?);
        let matte = finder.find_subject(&|w, h| cutout::draw_at(&pic, w, h), options.model, ctx)?;
        drop(pic);
        ctx.checkpoint()?;
        if matte.data.iter().all(|v| *v < 0.5) {
            return Err(JobError::fatal(
                "No clear subject was found in this photo. Open it in the editor and cut it out by hand.",
            ));
        }

        ctx.set_message("Fitting the edge");
        RemoveBackground {
            id: Some(layer),
            quality: options.model,
            found: Some(Found {
                matte: std::sync::Arc::new(matte),
                stamp,
            }),
        }
        .run(&mut doc)
        .map_err(JobError::fatal)?;
        if options.background != CutoutBackground::Transparent {
            ctx.set_message("Putting in the new background");
            let file = match &options.background {
                CutoutBackground::Picture { path } => Some(
                    self.read_background(Path::new(path), doc.depth)
                        .map_err(JobError::fatal)?,
                ),
                _ => None,
            };
            let settings = CutoutSettings {
                background: options.background.clone(),
                ..CutoutSettings::default()
            };
            SetCutout::new(layer, settings, file)
                .run(&mut doc)
                .map_err(JobError::fatal)?;
        }
        ctx.checkpoint()?;

        ctx.set_message("Saving");
        let export = options.export();
        let output = self.batch_output(input, "cutout", &export)?;
        let mut result = self.export_doc(&doc, output.path(), &export, ctx)?;
        result.source = input.display().to_string();
        result.source_bytes = std::fs::metadata(input).ok().map(|m| m.len());
        if matches!(options.format, ExportFormat::Jpeg | ExportFormat::Avif)
            && options.background == CutoutBackground::Transparent
        {
            result.notes.push(
                "This format has no transparency here, so the removed parts are white.".into(),
            );
        }

        // the layers, so the mask can be fixed later. the result stands without them.
        let project = self.batch_folder().join(format!("{}.vellum", new_uid()));
        let kept = std::fs::create_dir_all(self.batch_folder())
            .map_err(|err| err.to_string())
            .and_then(|()| format::save(&doc, &project, None));
        match kept {
            Ok(()) => result.editable = Some(project.display().to_string()),
            Err(err) => {
                tracing::warn!(%err, "a batch mask was not kept");
                result
                    .notes
                    .push("The mask could not be kept, so it cannot be fixed later.".into());
            }
        }
        Ok(result)
    }

    /// a free place for the result of `input`: next to it, or in the folder settings name
    pub(super) fn batch_output(
        &self,
        input: &Path,
        label: &str,
        export: &ExportOptions,
    ) -> Result<naming::Reserved, JobError> {
        let settings = self.app().settings.get();
        let folder = settings.export.output_folder.as_deref().map(Path::new);
        if let Some(folder) = folder {
            std::fs::create_dir_all(folder).map_err(JobError::failed)?;
        }
        Ok(naming::output_for(
            input,
            folder,
            Some(label),
            export.format.extension(),
        ))
    }

    pub(super) fn export_doc(
        &self,
        doc: &ImageDocument,
        path: &Path,
        options: &ExportOptions,
        ctx: &JobContext,
    ) -> Result<ToolResult, JobError> {
        let media = &self.inner.media;
        let hardware = media.hardware();
        let env = vellum_export::Env {
            ffmpeg: media.ffmpeg(),
            hardware: &hardware,
            allow_hardware: false,
            output_folder: None,
        };
        let margin = self.app().settings.get().export.safety_margin_percent;
        match crate::export::export(doc, path, options, &env, margin, ctx) {
            Ok(result) => Ok(result),
            Err(err) => {
                // a cancel shows as cancelled rather than as a failure
                ctx.checkpoint()?;
                Err(JobError::failed(err))
            }
        }
    }

    /// opens the layers behind a finished batch result, so its mask can be fixed. saving
    /// that tab writes the result again.
    pub fn open_batch_result(&self, job: JobId, window: &str) -> Result<DocumentInfo, String> {
        const GONE: &str = "That result is not there any more. Run the batch again.";
        let value = self
            .app()
            .jobs
            .snapshot(job)
            .filter(|j| j.state == JobState::Completed)
            .and_then(|j| j.result)
            .ok_or(GONE)?;
        let options: ExportOptions =
            serde_json::from_value(value["export"].clone()).map_err(|_| GONE)?;
        let done: ToolResult = serde_json::from_value(value).map_err(|_| GONE)?;
        let project = done
            .editable
            .map(PathBuf::from)
            .filter(|p| p.starts_with(self.batch_folder()) && p.is_file())
            .ok_or("The mask of that result was not kept. Run the batch again.")?;
        // asking again shows the tab already open
        let open = self
            .inner
            .fixes
            .lock()
            .iter()
            .find(|(_, f)| f.project == project)
            .map(|(id, _)| id.clone());
        if let Some(info) = open.and_then(|id| self.app().documents.info(&id).ok()) {
            return Ok(info);
        }

        let result = PathBuf::from(&done.path);
        let mut doc = format::open(&project)?;
        let name = Path::new(&done.source)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| display_name(&result));
        doc.title = format!("{name} cutout");
        doc.uid = new_uid();
        let meta = DocumentMeta {
            path: None,
            kind: Some(FileKind::Image),
            workspace: Workspace::Image,
            tool: None,
            inputs: Vec::new(),
            window: window.to_owned(),
        };
        let info = self.app().documents.open(doc, meta).map_err(failed)?;
        self.inner.fixes.lock().insert(
            info.id.clone(),
            FixLink {
                result,
                project,
                options,
            },
        );
        Ok(info)
    }

    /// `file.save` on a batch fix: writes the result again, over the one the batch made
    pub(super) fn save_fix(&self, id: &str, link: &FixLink) -> Result<SaveOutcome, String> {
        let doc = self.read(id, ImageDocument::clone)?;
        let me = self.clone();
        let (id, link) = (id.to_owned(), link.clone());
        let name = display_name(&link.result);
        self.app().jobs.submit(
            JobSpec::cpu(format!("Update {name}"))
                .owned_by(id.clone())
                .about(link.result.display().to_string()),
            move |ctx: &JobContext| {
                let result = me.export_doc(&doc, &link.result, &link.options, ctx)?;
                if let Err(err) = format::save(&doc, &link.project, None) {
                    tracing::warn!(%err, "the batch mask was not updated");
                }
                if me.app().documents.is_open(&id) {
                    me.app()
                        .documents
                        .mark_saved(&id)
                        .map_err(JobError::fatal)?;
                }
                me.app().notifications.push(
                    NewNotification::new(NotificationLevel::Success, format!("Updated {name}"))
                        .body(link.result.display().to_string()),
                );
                let mut value = serde_json::to_value(result)?;
                if let Some(v) = value.as_object_mut() {
                    v.insert("quiet".into(), true.into());
                }
                Ok(value)
            },
        );
        Ok(SaveOutcome::Started)
    }
}

/// a layered file is cut out as it looks, merged into one layer
fn one_layer(doc: &mut ImageDocument) -> Result<(), String> {
    if let [only] = doc.layers.as_slice()
        && cutout::subject(doc, only.id).is_ok()
        && only.mask.is_none()
    {
        doc.active = Some(only.id);
        return Ok(());
    }
    let merged = flatten::merged(doc, doc.canvas(), doc.depth)?;
    let id = doc.new_id();
    doc.layers = vec![Layer::pixels(id, "Background", merged)];
    doc.active = Some(id);
    Ok(())
}

#[cfg(test)]
mod defaults {
    use super::*;

    #[test]
    fn the_window_gets_the_same_defaults() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/bindings/batchDefaults.json");
        let mut text = serde_json::to_string_pretty(&BatchCutoutOptions::default()).unwrap();
        text.push('\n');
        if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
            std::fs::write(&path, text).unwrap();
        }
    }
}

#[cfg(test)]
#[path = "batch_tests.rs"]
mod tests;
