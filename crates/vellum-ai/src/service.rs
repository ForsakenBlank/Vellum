//! the ai core as the running app uses it: the runtime, the models on disk, downloads as
//! jobs, and an event telling the settings page when the list changes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ort::session::Session;
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::json;
use ts_rs::TS;
use vellum_core::JobError;
use vellum_core::app::AppServices;
use vellum_core::events::{Event, EventBus};
use vellum_core::jobs::{JobContext, JobId, JobQueue, JobSpec, JobState};
use vellum_core::notifications::{NewNotification, NotificationCenter, NotificationLevel};

use crate::download::{self, Fetcher, HttpFetcher};
use crate::error::AiError;
use crate::fallback::{self, Attempt, Fallback, Tiling};
use crate::objects;
use crate::provider::{AiProvider, Device};
use crate::registry::{self, MODELS, ModelSpec, Task};
use crate::runtime::{self, Runtime, RuntimeStatus};
use crate::store::ModelStore;

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(tag = "state", rename_all = "camelCase")]
#[ts(export)]
pub enum ModelState {
    Installed,
    Downloading {
        job: JobId,
    },
    /// a download stopped part way; downloading again carries on from there
    Partial,
    NotInstalled,
}

/// one model as the settings page lists it
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModelEntry {
    pub id: String,
    pub name: String,
    pub purpose: String,
    pub task: Task,
    pub licence: String,
    pub licence_url: String,
    pub source: String,
    /// what a download fetches
    #[ts(type = "number")]
    pub download_bytes: u64,
    /// what it takes on disk now, partial downloads included
    #[ts(type = "number")]
    pub disk_bytes: u64,
    pub state: ModelState,
}

/// a folder in the models folder that no registry entry owns, eg from an older vellum
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UnknownModel {
    pub name: String,
    #[ts(type = "number")]
    pub disk_bytes: u64,
}

/// the whole models list, sent as `ai:models` whenever it changes
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModelsOverview {
    pub models: Vec<ModelEntry>,
    pub unknown: Vec<UnknownModel>,
    /// where models are kept
    pub folder: String,
    #[ts(type = "number")]
    pub disk_bytes: u64,
}

impl Event for ModelsOverview {
    const NAME: &'static str = "ai:models";
}

/// what asking for a model gives back
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelReady {
    /// installed: open this file
    Ready(PathBuf),
    /// not there yet: this job downloads it
    Downloading(JobId),
}

type ProviderFn = Arc<dyn Fn() -> AiProvider + Send + Sync>;

#[derive(Clone)]
pub struct AiService {
    inner: Arc<Inner>,
}

struct Inner {
    runtime: Runtime,
    store: ModelStore,
    fetcher: Arc<dyn Fetcher>,
    jobs: JobQueue,
    bus: EventBus,
    provider: ProviderFn,
    notifications: Option<NotificationCenter>,
    /// model id to the job downloading it
    downloads: Mutex<HashMap<&'static str, JobId>>,
    /// answers clicks and hovers, so it stays open once one was asked for
    decoder: Mutex<Option<Session>>,
    /// the object remover's model between two strokes
    filler: Mutex<Resting>,
}

/// opening the object remover's model takes longer than filling a hole with it, so it stays
/// open this long in case there is another
const REST: Duration = Duration::from_secs(180);

/// a session nobody is using right now
#[derive(Default)]
struct Resting {
    session: Option<(Device, Session)>,
    /// when it was put here
    since: Option<Instant>,
    /// a thread is waiting to close it
    watched: bool,
}

impl AiService {
    /// starts the ai core for the app. models live in `{data}/ai/models`; onnx runtime is
    /// looked for as `runtime::candidate_paths` describes.
    pub fn start(app: &AppServices) -> Self {
        let root = app.paths.data_dir.join("ai");
        let settings = app.settings.get();
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf));
        let candidates = runtime::candidate_paths(
            settings.ai.runtime_path.as_deref().map(Path::new),
            std::env::var_os("ORT_DYLIB_PATH").map(PathBuf::from),
            exe_dir.as_deref(),
            &root,
        );
        let runtime = Runtime::load(&candidates);
        let store = app.settings.clone();
        Self::new(
            runtime,
            ModelStore::new(root.join("models")),
            Arc::new(HttpFetcher::new()),
            app.jobs.clone(),
            app.bus.clone(),
            Arc::new(move || store.get().ai.provider),
            Some(app.notifications.clone()),
        )
    }

    pub fn new(
        runtime: Runtime,
        store: ModelStore,
        fetcher: Arc<dyn Fetcher>,
        jobs: JobQueue,
        bus: EventBus,
        provider: ProviderFn,
        notifications: Option<NotificationCenter>,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                runtime,
                store,
                fetcher,
                jobs,
                bus,
                provider,
                notifications,
                downloads: Mutex::new(HashMap::new()),
                decoder: Mutex::new(None),
                filler: Mutex::default(),
            }),
        }
    }

    pub fn runtime(&self) -> &Runtime {
        &self.inner.runtime
    }

    pub fn store(&self) -> &ModelStore {
        &self.inner.store
    }

    pub fn provider(&self) -> AiProvider {
        (self.inner.provider)()
    }

    pub fn status(&self) -> RuntimeStatus {
        self.inner.runtime.status(self.provider())
    }

    pub fn overview(&self) -> ModelsOverview {
        let store = &self.inner.store;
        let downloads = self.inner.downloads.lock().clone();
        let models: Vec<ModelEntry> = MODELS
            .iter()
            .map(|spec| {
                let disk_bytes = store.bytes_on_disk(spec);
                let state = if let Some(job) = downloads.get(spec.id) {
                    ModelState::Downloading { job: *job }
                } else if store.is_installed(spec) {
                    ModelState::Installed
                } else if disk_bytes > 0 {
                    ModelState::Partial
                } else {
                    ModelState::NotInstalled
                };
                ModelEntry {
                    id: spec.id.to_owned(),
                    name: spec.name.to_owned(),
                    purpose: spec.purpose.to_owned(),
                    task: spec.task,
                    licence: spec.licence.spdx.to_owned(),
                    licence_url: spec.licence.url.to_owned(),
                    source: spec.source.to_owned(),
                    download_bytes: spec.size(),
                    disk_bytes,
                    state,
                }
            })
            .collect();
        let unknown: Vec<UnknownModel> = store
            .folders()
            .into_iter()
            .filter(|f| f.spec.is_none())
            .map(|f| UnknownModel {
                name: f.name,
                disk_bytes: f.bytes,
            })
            .collect();
        let disk_bytes = models.iter().map(|m| m.disk_bytes).sum::<u64>()
            + unknown.iter().map(|u| u.disk_bytes).sum::<u64>();
        ModelsOverview {
            models,
            unknown,
            folder: store.root().display().to_string(),
            disk_bytes,
        }
    }

    fn changed(&self) {
        self.inner.bus.emit(self.overview());
    }

    /// the file to open for a model, or the job fetching it. this is "download on first
    /// use": a tool asks, and the first time it gets a job to wait for.
    pub fn ensure(&self, id: &str) -> Result<ModelReady, AiError> {
        let spec = registry::find(id).ok_or_else(|| AiError::UnknownModel(id.to_owned()))?;
        if !self.inner.downloads.lock().contains_key(spec.id) && self.inner.store.is_installed(spec)
        {
            return Ok(ModelReady::Ready(self.inner.store.main_path(spec)));
        }
        self.download(id).map(ModelReady::Downloading)
    }

    /// like `ensure`, from inside another job: waits for the download, showing its progress
    /// as the job's own, and returns the file to open. cancelling the job also stops a
    /// download it started; the next one carries on from there.
    pub fn wait_for_model(&self, id: &str, ctx: &JobContext) -> Result<PathBuf, JobError> {
        let mine = registry::find(id)
            .is_some_and(|spec| !self.inner.downloads.lock().contains_key(spec.id));
        loop {
            match self.ensure(id)? {
                ModelReady::Ready(path) => return Ok(path),
                ModelReady::Downloading(job) => {
                    let name = registry::find(id).map_or(id, |s| s.name);
                    ctx.set_message(format!("Downloading {name}, only this once"));
                    if let Err(stop) = ctx.checkpoint() {
                        if mine {
                            let _ = self.inner.jobs.cancel(job);
                        }
                        return Err(stop);
                    }
                    let done = self.inner.jobs.wait(job, Duration::from_millis(250));
                    if let Some(progress) = self.inner.jobs.snapshot(job).and_then(|s| s.progress) {
                        ctx.set_progress(progress);
                    }
                    match done.map(|s| (s.state, s.error)) {
                        None | Some((JobState::Completed, _)) => {}
                        Some((JobState::Cancelled, _)) => return Err(JobError::Cancelled),
                        Some((_, error)) => {
                            return Err(JobError::fatal(
                                error.unwrap_or_else(|| format!("{name} could not be downloaded.")),
                            ));
                        }
                    }
                }
            }
        }
    }

    /// runs a model on an image of `width` by `height`, falling back to tiles and then the
    /// processor when memory runs out. `run` gets each attempt in turn and does the work
    /// (open a session on its device, run whole or tiled). when a fallback was needed the
    /// user is told with a notification, and the returned `Fallback` carries the same
    /// sentence for the job's message.
    pub fn run_with_fallback<T>(
        &self,
        tool: &str,
        width: u32,
        height: u32,
        tiling: Tiling,
        run: impl FnMut(&Attempt) -> Result<T, AiError>,
    ) -> Result<(T, Fallback), AiError> {
        if !self.inner.runtime.is_loaded() {
            return Err(AiError::RuntimeMissing);
        }
        let choice = self.inner.runtime.choose(self.provider());
        let attempts = fallback::plan(choice.device, width, height, tiling);
        let (value, fb) = fallback::run(&attempts, run)?;
        if let Some(device) = fb.broken {
            self.inner.runtime.mark_broken(device);
        }
        if let (Some(message), Some(centre)) = (&fb.message, &self.inner.notifications) {
            centre.push(NewNotification::new(NotificationLevel::Info, tool).body(message.clone()));
        }
        Ok((value, fb))
    }

    /// uses the model that answers clicks, opening it the first time
    pub(crate) fn with_decoder<T>(
        &self,
        work: impl FnOnce(&mut Session) -> Result<T, AiError>,
    ) -> Result<T, AiError> {
        let mut slot = self.inner.decoder.lock();
        if let Some(session) = slot.as_mut() {
            return work(session);
        }
        let spec = objects::model();
        if !self.inner.store.is_installed(spec) {
            return Err(AiError::NotInstalled {
                name: spec.name.to_owned(),
            });
        }
        let path = self.inner.store.dir(spec).join(objects::DECODER);
        let session = self.inner.runtime.session(&path, objects::DECODER_DEVICE)?;
        work(slot.insert(session))
    }

    /// the object remover's model if it is still open on the device models run on now
    pub(crate) fn take_filler(&self) -> Option<(Device, Session)> {
        let device = self.runtime().choose(self.provider()).device;
        let kept = self.inner.filler.lock().session.take();
        kept.filter(|(on, _)| *on == device)
    }

    /// keeps the object remover's model open for a while
    pub(crate) fn rest_filler(&self, session: (Device, Session)) {
        let mut resting = self.inner.filler.lock();
        resting.session = Some(session);
        resting.since = Some(Instant::now());
        if std::mem::replace(&mut resting.watched, true) {
            return;
        }
        // it holds most of a gigabyte, so it must not stay forever
        let inner = Arc::downgrade(&self.inner);
        let spawned = std::thread::Builder::new()
            .name("vellum-ai-rest".into())
            .spawn(move || {
                let mut wait = REST;
                loop {
                    std::thread::sleep(wait);
                    let Some(inner) = inner.upgrade() else { return };
                    let mut resting = inner.filler.lock();
                    let rested = resting.since.map_or(REST, |s| s.elapsed());
                    if resting.session.is_none() || rested >= REST {
                        resting.session = None;
                        resting.watched = false;
                        return;
                    }
                    wait = REST - rested;
                }
            });
        if spawned.is_err() {
            resting.session = None;
            resting.watched = false;
        }
    }

    /// starts downloading a model, or returns the job already doing it
    pub fn download(&self, id: &str) -> Result<JobId, AiError> {
        let spec = registry::find(id).ok_or_else(|| AiError::UnknownModel(id.to_owned()))?;
        let mut downloads = self.inner.downloads.lock();
        if let Some(job) = downloads.get(spec.id) {
            return Ok(*job);
        }
        let service = self.clone();
        let task = move |ctx: &JobContext| -> Result<serde_json::Value, JobError> {
            // a retry from the jobs panel runs this again after it was taken off the list
            let fresh = service
                .inner
                .downloads
                .lock()
                .insert(spec.id, ctx.id())
                .is_none();
            if fresh {
                service.changed();
            }
            let result = download::download(
                &service.inner.store,
                spec,
                service.inner.fetcher.as_ref(),
                |done, total| {
                    ctx.set_progress_steps(done, total);
                    !ctx.is_cancelled()
                },
            );
            match result {
                Ok(()) => {
                    // the job is still listed until it returns; take it off first so
                    // the event says installed
                    service.finish_download(spec);
                    Ok(json!({ "model": spec.id }))
                }
                // only a dropped connection is worth trying again; a bad checksum from
                // the same url would just come back
                Err(AiError::Download(message)) => {
                    if ctx.attempt() >= MAX_RETRIES {
                        service.finish_download(spec);
                    }
                    Err(JobError::failed(message))
                }
                Err(AiError::Cancelled) => {
                    service.finish_download(spec);
                    Err(JobError::Cancelled)
                }
                Err(err) => {
                    service.finish_download(spec);
                    Err(JobError::fatal(err))
                }
            }
        };
        let job = self.inner.jobs.submit(
            JobSpec::io(format!("Download {}", spec.name))
                .with_retries(MAX_RETRIES, Duration::from_secs(5)),
            task,
        );
        downloads.insert(spec.id, job);
        drop(downloads);
        self.changed();
        Ok(job)
    }

    fn finish_download(&self, spec: &ModelSpec) {
        self.inner.downloads.lock().remove(spec.id);
        self.changed();
    }

    /// deletes a model folder, known or not. a download in progress is cancelled first.
    pub fn delete(&self, name: &str) -> Result<u64, AiError> {
        let job = self.inner.downloads.lock().remove(name);
        if let Some(job) = job {
            let _ = self.inner.jobs.cancel(job);
            // the job stops at its next chunk; wait so its file handle is closed
            let _ = self.inner.jobs.wait(job, Duration::from_secs(10));
        }
        if name == objects::model().id {
            // an open file cannot be deleted on windows
            *self.inner.decoder.lock() = None;
        }
        if registry::find(name).is_some_and(|m| m.task == Task::RemoveObject) {
            self.inner.filler.lock().session = None;
        }
        let freed = self
            .inner
            .store
            .delete(name)
            .map_err(|e| AiError::io("The model could not be deleted", &e));
        self.changed();
        freed
    }
}

/// a dropped connection is tried again this many times, resuming each time
const MAX_RETRIES: u32 = 3;

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use vellum_core::jobs::JobLimits;

    use super::*;
    use crate::download::Fetched;

    /// serves the same bytes for every url; the checksum then fails, which is enough to
    /// see jobs start and finish
    struct Junk;

    impl Fetcher for Junk {
        fn open(&self, _url: &str, _from: u64) -> Result<Fetched, AiError> {
            Ok(Fetched {
                body: Box::new(Cursor::new(b"junk".to_vec())),
                resumed: false,
            })
        }
    }

    fn service(dir: &Path) -> AiService {
        let bus = EventBus::new();
        AiService::new(
            Runtime::unavailable("not in tests"),
            ModelStore::new(dir),
            Arc::new(Junk),
            JobQueue::new(
                JobLimits {
                    cpu: 1,
                    gpu: 1,
                    io: 2,
                },
                bus.clone(),
            ),
            bus,
            Arc::new(|| AiProvider::Auto),
            None,
        )
    }

    /// the ui keeps its own map from event names to types, see `ui/src/lib/events.ts`
    #[test]
    fn ui_event_map_lists_ai_events() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../ui/src/lib/events.ts");
        let source = std::fs::read_to_string(path).unwrap();
        assert!(source.contains(&format!("\"{}\"", ModelsOverview::NAME)));
    }

    #[test]
    fn lists_every_model_as_not_installed_at_first() {
        let dir = tempfile::tempdir().unwrap();
        let ai = service(dir.path());
        let overview = ai.overview();
        assert_eq!(overview.models.len(), MODELS.len());
        assert!(
            overview
                .models
                .iter()
                .all(|m| m.state == ModelState::NotInstalled)
        );
        assert_eq!(overview.disk_bytes, 0);
    }

    #[test]
    fn a_bad_download_fails_its_job_and_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let ai = service(dir.path());
        let ready = ai.ensure("yunet").unwrap();
        let ModelReady::Downloading(job) = ready else {
            panic!("should download");
        };
        // asking again while it runs gives the same job
        assert_eq!(ai.download("yunet").ok(), Some(job));
        let done = ai.inner.jobs.wait(job, Duration::from_secs(10)).unwrap();
        assert_eq!(done.state, JobState::Failed);
        assert!(
            done.error
                .unwrap_or_default()
                .contains("is 4 bytes but should be")
        );
        let entry = ai
            .overview()
            .models
            .into_iter()
            .find(|m| m.id == "yunet")
            .unwrap();
        assert_eq!(entry.state, ModelState::NotInstalled);
    }

    #[test]
    fn unknown_ids_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let ai = service(dir.path());
        assert_eq!(
            ai.ensure("codeformer").err(),
            Some(AiError::UnknownModel("codeformer".into()))
        );
    }

    #[test]
    fn delete_frees_known_and_unknown_folders() {
        let dir = tempfile::tempdir().unwrap();
        let ai = service(dir.path());
        std::fs::create_dir_all(dir.path().join("lama")).unwrap();
        std::fs::write(
            dir.path().join("lama").join("lama_fp32.onnx.part"),
            [0u8; 100],
        )
        .unwrap();
        std::fs::create_dir_all(dir.path().join("retired")).unwrap();
        std::fs::write(dir.path().join("retired").join("a.onnx"), [0u8; 7]).unwrap();
        let overview = ai.overview();
        let lama = overview.models.iter().find(|m| m.id == "lama").unwrap();
        assert_eq!(lama.state, ModelState::Partial);
        assert_eq!(
            overview.unknown,
            vec![UnknownModel {
                name: "retired".into(),
                disk_bytes: 7
            }]
        );
        assert_eq!(overview.disk_bytes, 107);
        assert_eq!(ai.delete("lama").unwrap(), 100);
        assert_eq!(ai.delete("retired").unwrap(), 7);
        assert_eq!(ai.overview().disk_bytes, 0);
    }
}
