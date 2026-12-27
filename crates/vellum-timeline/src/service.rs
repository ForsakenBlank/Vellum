//! timeline projects in the app: making, opening and saving them.
//!
//! everything else goes through the document manager, which runs the commands and keeps
//! each project's history. what a project holds is read with `DocumentManager::read`, where
//! a clone is cheap enough to take away and use without holding anyone up.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::json;
use vellum_core::app::{AppServices, SaveOutcome};
use vellum_core::command::CommandRecord;
use vellum_core::documents::{DocumentInfo, DocumentMeta, DocumentModel, RenameDocument};
use vellum_core::files::{FileKind, Workspace, display_name};
use vellum_core::jobs::{JobContext, JobError, JobId, JobSpec};
use vellum_core::notifications::{NewNotification, NotificationLevel};

use crate::format;
use crate::model::Project;

#[derive(Clone)]
pub struct TimelineService {
    app: AppServices,
    untitled: Arc<AtomicU32>,
}

fn failed(err: impl std::fmt::Display) -> String {
    err.to_string()
}

fn is_project(path: &Path) -> bool {
    FileKind::of_path(path) == Some(FileKind::Project)
}

impl TimelineService {
    /// registers timeline projects with the app: their commands, crash recovery, opening
    /// `.vellum` files that hold one, and saving
    pub fn start(app: &AppServices) -> Self {
        app.documents.register_type::<Project>();
        let service = Self {
            app: app.clone(),
            untitled: Arc::default(),
        };
        let opener = service.clone();
        app.set_project_opener(
            format::KIND,
            Arc::new(move |path, _, window| opener.open_file(path, window)),
        );
        let saver = service.clone();
        app.set_saver(Project::TYPE, Arc::new(move |id| saver.save(id)));
        service
    }

    /// a new empty project in the video workspace
    pub fn new_project(&self, window: &str) -> Result<DocumentInfo, String> {
        let n = self.untitled.fetch_add(1, Ordering::Relaxed) + 1;
        let meta = DocumentMeta {
            path: None,
            kind: Some(FileKind::Project),
            workspace: Workspace::Video,
            tool: None,
            inputs: Vec::new(),
            window: window.to_owned(),
        };
        self.app
            .documents
            .open(Project::new(format!("Untitled project {n}")), meta)
            .map_err(failed)
    }

    /// opens a project file. the tab appears at once and the file is read in a background
    /// job.
    pub fn open_file(&self, path: &Path, window: &str) -> Result<DocumentInfo, String> {
        let mut meta = DocumentMeta::for_file(path.to_path_buf(), FileKind::Project);
        meta.workspace = Workspace::Video;
        meta.window = window.to_owned();
        let project = Project {
            loading: Some(path.display().to_string()),
            ..Project::new("")
        };
        let info = self.app.documents.open(project, meta).map_err(failed)?;
        let (app, id, path) = (self.app.clone(), info.id.clone(), path.to_path_buf());
        let name = display_name(&path);
        self.app.jobs.submit(
            JobSpec::io(format!("Open {name}"))
                .background()
                .owned_by(id.clone())
                .about(path.display().to_string()),
            move |ctx: &JobContext| {
                ctx.checkpoint()?;
                match format::open(&path) {
                    // the tab may have been closed while the file was read
                    Ok(_) if !app.documents.is_open(&id) => {}
                    Ok(project) => app
                        .documents
                        .replace(&id, project)
                        .map_err(JobError::fatal)?,
                    Err(err) => {
                        let _ = app.documents.close(&id);
                        app.notifications.push(
                            NewNotification::new(
                                NotificationLevel::Error,
                                format!("{name} could not be opened"),
                            )
                            .body(err),
                        );
                    }
                }
                Ok(json!({}))
            },
        );
        Ok(info)
    }

    /// `file.save`: saves to the project's file, or asks where to save
    pub fn save(&self, id: &str) -> Result<SaveOutcome, String> {
        let info = self.app.documents.info(id).map_err(failed)?;
        match info.path.map(PathBuf::from) {
            Some(path) if is_project(&path) => {
                self.save_to(id, &path)?;
                Ok(SaveOutcome::Started)
            }
            _ => Ok(SaveOutcome::NeedsPath),
        }
    }

    /// saves to a new `.vellum` file and keeps working in it
    pub fn save_as(&self, id: &str, path: &Path) -> Result<JobId, String> {
        if is_project(path) {
            self.save_to(id, path)
        } else {
            self.save_to(id, &path.with_extension("vellum"))
        }
    }

    fn save_to(&self, id: &str, path: &Path) -> Result<JobId, String> {
        let (project, step) = self
            .app
            .documents
            .begin_save(id, Project::clone)
            .map_err(failed)?;
        if project.loading.is_some() {
            return Err("The project is still opening. Try again in a moment.".into());
        }
        let (app, id, path) = (self.app.clone(), id.to_owned(), path.to_path_buf());
        let name = display_name(&path);
        Ok(self.app.jobs.submit(
            JobSpec::io(format!("Save {name}"))
                .owned_by(id.clone())
                .about(path.display().to_string()),
            move |ctx: &JobContext| {
                ctx.checkpoint()?;
                format::save(&project, &path).map_err(JobError::failed)?;
                let docs = &app.documents;
                // the file is written whether or not the tab is still there
                if let Ok(info) = docs.info(&id) {
                    if info.path.as_deref() != Some(path.display().to_string().as_str()) {
                        docs.set_path(&id, path.clone()).map_err(JobError::fatal)?;
                    }
                    docs.finish_save(&id, step).map_err(JobError::fatal)?;
                    if !project.title.is_empty() {
                        take_name(&app, &id, &path);
                    }
                }
                Ok(json!({ "path": path.display().to_string() }))
            },
        ))
    }
}

/// a new project takes its name from the file it was first saved as
fn take_name(app: &AppServices, id: &str, path: &Path) {
    let docs = &app.documents;
    let Some(stem) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
        return;
    };
    let saved = docs.info(id).is_ok_and(|i| !i.dirty);
    let rename = CommandRecord::new(RenameDocument::KIND, json!({ "title": stem }));
    if docs.execute(id, &rename).is_ok() && saved {
        // the name is not in the file, so having changed it leaves nothing to save
        let _ = docs.mark_saved(id);
    }
}
