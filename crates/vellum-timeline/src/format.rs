//! storing projects: the state autosave keeps, and the `.vellum` file.
//!
//! a timeline project is all manifest. its media stays where it is on disk and is named by
//! path, both in full and as seen from the project's folder, so a project that moves
//! together with its media finds it again.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vellum_core::bundle::{Bundle, BundleWriter};
use vellum_core::command::CommandRegistry;
use vellum_core::documents::{DocumentError, DocumentModel};

use crate::model::{MediaId, Project};

/// what the manifest calls this kind of project
pub const KIND: &str = "timeline";

/// goes up when an older vellum could not read, or would misread, what this one writes.
/// new fields with a default do not need that.
pub const FORMAT_VERSION: u32 = 1;

/// a project's manifest, and its state for autosave and the window
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProjectState {
    /// always "timeline", and first, so a file says early what it is
    pub kind: String,
    pub format: u32,
    /// only in files: where media is from the project's folder, with `/` between folders
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[ts(optional, as = "Option<BTreeMap<MediaId, String>>")]
    pub nearby: BTreeMap<MediaId, String>,
    pub project: Project,
}

impl ProjectState {
    fn of(project: &Project) -> Self {
        Self {
            kind: KIND.to_owned(),
            format: FORMAT_VERSION,
            nearby: BTreeMap::new(),
            project: project.clone(),
        }
    }

    /// the project, once it is known to be one this version can work on
    fn into_project(self) -> Result<Project, String> {
        if self.kind != KIND {
            return Err(format!(
                "This is a Vellum {} project, not a timeline.",
                self.kind
            ));
        }
        if self.format > FORMAT_VERSION {
            return Err(
                "This project was made by a newer version of Vellum. Update Vellum to open it."
                    .into(),
            );
        }
        self.project
            .check()
            .map_err(|e| format!("This project is damaged. {e}"))?;
        Ok(self.project)
    }
}

/// the way from a folder to a file, or none if they share no root (two windows drives)
fn way(from: &Path, to: &Path) -> Option<String> {
    let (from, to): (Vec<_>, Vec<_>) = (from.components().collect(), to.components().collect());
    let shared = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    if shared == 0 {
        return None;
    }
    let up = from[shared..].iter().map(|_| Some(".."));
    let down = to[shared..].iter().map(|c| c.as_os_str().to_str());
    up.chain(down)
        .collect::<Option<Vec<_>>>()
        .map(|parts| parts.join("/"))
}

/// follows a way from [`way`] without leaving `..` in the path
fn follow(from: &Path, way: &str) -> PathBuf {
    let mut path = from.to_path_buf();
    for part in Path::new(way).components() {
        match part {
            Component::ParentDir => {
                path.pop();
            }
            part => path.push(part),
        }
    }
    path
}

/// writes a project to a `.vellum` file
pub fn save(project: &Project, path: &Path) -> Result<(), String> {
    let mut state = ProjectState::of(project);
    // the file's own name is the title from here on
    state.project.title.clear();
    if let Some(folder) = path.parent() {
        state.nearby = project
            .media
            .iter()
            .filter_map(|m| Some((m.id, way(folder, Path::new(&m.file.path))?)))
            .collect();
    }
    let mut file = BundleWriter::create(path)?;
    file.add_manifest(&state)?;
    file.finish()
}

/// opens a `.vellum` file, or a folder unzipped from one. media that is not where it was,
/// but is where it was from the project, is found there. anything else that is missing
/// keeps its path, to be relinked.
pub fn open(path: &Path) -> Result<Project, String> {
    let state: ProjectState = Bundle::open(path)?.manifest()?;
    let nearby = state.nearby.clone();
    let mut project = state.into_project()?;
    let Some(folder) = path.parent() else {
        return Ok(project);
    };
    for item in &mut project.media {
        if Path::new(&item.file.path).exists() {
            continue;
        }
        if let Some(found) = nearby.get(&item.id).map(|way| follow(folder, way))
            && found.exists()
            && let Some(found) = found.to_str()
        {
            Arc::make_mut(item).file.path = found.to_owned();
        }
    }
    Ok(project)
}

impl DocumentModel for Project {
    const TYPE: &'static str = KIND;

    fn commands() -> CommandRegistry<Self> {
        crate::commands::registry()
    }

    fn to_state(&self) -> Result<serde_json::Value, DocumentError> {
        Ok(serde_json::to_value(ProjectState::of(self))?)
    }

    fn from_state(state: serde_json::Value) -> Result<Self, DocumentError> {
        let state: ProjectState = serde_json::from_value(state)?;
        // vellum went down while the file was still opening, so there is nothing here yet
        if let Some(path) = &state.project.loading {
            return open(Path::new(path)).map_err(DocumentError::State);
        }
        state.into_project().map_err(DocumentError::State)
    }

    /// projects opened from a file show the file's name
    fn title(&self) -> Option<String> {
        (!self.title.is_empty()).then(|| self.title.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ways_between_folders() {
        let to = |from: &str, to: &str| way(Path::new(from), Path::new(to));
        assert_eq!(to("/a/b", "/a/b/c.mp4").as_deref(), Some("c.mp4"));
        assert_eq!(to("/a/b", "/a/m/c.mp4").as_deref(), Some("../m/c.mp4"));
        assert_eq!(to("/a/b/c", "/x.mp4").as_deref(), Some("../../../x.mp4"));
        assert_eq!(to("a", "b.mp4"), None);
        for (from, target) in [("/a/b", "/a/m/c.mp4"), ("/a", "/a/b/c.mp4")] {
            let way = to(from, target).unwrap();
            assert_eq!(follow(Path::new(from), &way), Path::new(target));
        }
    }
}
