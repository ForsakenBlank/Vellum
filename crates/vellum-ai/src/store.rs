//! where downloaded models live: one folder per model under the app data folder.
//!
//! ```text
//! {data}/ai/models/birefnet/model.onnx
//! {data}/ai/models/birefnet/model.onnx.part   a download in progress, resumed next time
//! {data}/ai/models/birefnet/verified.json     written once every file passed its checksum
//! ```
//!
//! a model counts as installed only when `verified.json` lists the same files, sizes and
//! hashes as the registry and every file still has its size. hashing a gigabyte on every
//! start would be slow, so the full hash runs once, when the download finishes.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::registry::{self, ModelFile, ModelSpec};

const MARKER: &str = "verified.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Marker {
    files: Vec<MarkerFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct MarkerFile {
    name: String,
    size: u64,
    sha256: String,
}

impl Marker {
    fn of(spec: &ModelSpec) -> Self {
        Self {
            files: spec
                .files
                .iter()
                .map(|f| MarkerFile {
                    name: f.name.to_owned(),
                    size: f.size,
                    sha256: f.sha256.to_owned(),
                })
                .collect(),
        }
    }
}

/// a model folder on disk
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    /// the folder name, which is the model id for known models
    pub name: String,
    pub bytes: u64,
    /// none for a folder no registry entry owns, eg a model an older vellum used
    pub spec: Option<&'static ModelSpec>,
    pub installed: bool,
}

#[derive(Debug, Clone)]
pub struct ModelStore {
    root: PathBuf,
}

impl ModelStore {
    /// `root` is usually `{data}/ai/models`
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn dir(&self, spec: &ModelSpec) -> PathBuf {
        self.root.join(spec.id)
    }

    pub fn file_path(&self, spec: &ModelSpec, file: &ModelFile) -> PathBuf {
        self.dir(spec).join(file.name)
    }

    pub fn part_path(&self, spec: &ModelSpec, file: &ModelFile) -> PathBuf {
        self.dir(spec).join(format!("{}.part", file.name))
    }

    /// the file a session opens, once the model is installed
    pub fn main_path(&self, spec: &ModelSpec) -> PathBuf {
        self.file_path(spec, spec.main_file())
    }

    /// true when every file was verified and still has its size
    pub fn is_installed(&self, spec: &ModelSpec) -> bool {
        let marker = std::fs::read(self.dir(spec).join(MARKER))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Marker>(&bytes).ok());
        if marker.as_ref() != Some(&Marker::of(spec)) {
            return false;
        }
        spec.files.iter().all(|f| {
            std::fs::metadata(self.file_path(spec, f))
                .is_ok_and(|m| m.is_file() && m.len() == f.size)
        })
    }

    /// records that every file passed its checksum
    pub fn mark_verified(&self, spec: &ModelSpec) -> std::io::Result<()> {
        let path = self.dir(spec).join(MARKER);
        let tmp = path.with_extension("json.tmp");
        let json = serde_json::to_vec_pretty(&Marker::of(spec)).map_err(std::io::Error::other)?;
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, &path)
    }

    /// bytes a model takes on disk, finished files and partial downloads alike
    pub fn bytes_on_disk(&self, spec: &ModelSpec) -> u64 {
        folder_size(&self.dir(spec))
    }

    /// removes a model and everything in its folder. returns the bytes freed.
    pub fn delete(&self, name: &str) -> std::io::Result<u64> {
        // only a plain folder name inside the models folder, never a path
        if name.is_empty() || name.contains(['/', '\\']) || name == "." || name == ".." {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "not a model folder",
            ));
        }
        let dir = self.root.join(name);
        let bytes = folder_size(&dir);
        match std::fs::remove_dir_all(&dir) {
            Ok(()) => Ok(bytes),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(0),
            Err(err) => Err(err),
        }
    }

    /// every model folder on disk, known or not, sorted by name
    pub fn folders(&self) -> Vec<Folder> {
        let Ok(entries) = std::fs::read_dir(&self.root) else {
            return Vec::new();
        };
        let mut out: Vec<Folder> = entries
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter_map(|e| {
                let name = e.file_name().to_str()?.to_owned();
                let spec = registry::find(&name);
                Some(Folder {
                    bytes: folder_size(&e.path()),
                    installed: spec.is_some_and(|s| self.is_installed(s)),
                    spec,
                    name,
                })
            })
            .collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }
}

fn folder_size(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => folder_size(&e.path()),
            Ok(_) => e.metadata().map(|m| m.len()).unwrap_or(0),
            Err(_) => 0,
        })
        .sum()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::checksum::StreamHasher;
    use crate::registry::Licence;

    /// a two file model whose contents are known, for store and download tests
    pub fn fake_spec(a: &'static [u8], b: &'static [u8]) -> ModelSpec {
        let hash = |bytes: &[u8]| {
            let mut h = StreamHasher::new();
            h.update(bytes);
            &*Box::leak(h.finish().into_boxed_str())
        };
        let files: &'static [ModelFile] = Box::leak(Box::new([
            ModelFile {
                name: "net.onnx",
                url: "https://example.com/net.onnx",
                size: a.len() as u64,
                sha256: hash(a),
            },
            ModelFile {
                name: "net.onnx_data",
                url: "https://example.com/net.onnx_data",
                size: b.len() as u64,
                sha256: hash(b),
            },
        ]));
        ModelSpec {
            id: "fake",
            name: "Fake",
            purpose: "tests",
            task: crate::registry::Task::Depth,
            step: "7a",
            default_for_task: false,
            files,
            licence: Licence {
                spdx: "MIT",
                url: "",
            },
            source: "",
        }
    }

    #[test]
    fn installed_needs_the_marker_and_every_file() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let spec = fake_spec(b"graph", b"weights!");
        assert!(!store.is_installed(&spec));
        std::fs::create_dir_all(store.dir(&spec)).unwrap();
        std::fs::write(store.file_path(&spec, &spec.files[0]), b"graph").unwrap();
        std::fs::write(store.file_path(&spec, &spec.files[1]), b"weights!").unwrap();
        // files alone are not enough: nothing says they were checked
        assert!(!store.is_installed(&spec));
        store.mark_verified(&spec).unwrap();
        assert!(store.is_installed(&spec));
        assert_eq!(
            store.bytes_on_disk(&spec),
            5 + 8
                + std::fs::metadata(store.dir(&spec).join(MARKER))
                    .unwrap()
                    .len()
        );
        // a file that lost bytes is not installed any more
        std::fs::write(store.file_path(&spec, &spec.files[1]), b"weig").unwrap();
        assert!(!store.is_installed(&spec));
    }

    #[test]
    fn a_registry_change_makes_a_model_stale() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let old = fake_spec(b"graph", b"weights!");
        std::fs::create_dir_all(store.dir(&old)).unwrap();
        std::fs::write(store.file_path(&old, &old.files[0]), b"graph").unwrap();
        std::fs::write(store.file_path(&old, &old.files[1]), b"weights!").unwrap();
        store.mark_verified(&old).unwrap();
        // same sizes, new contents upstream: the marker no longer matches
        let new = fake_spec(b"GRAPH", b"WEIGHTS!");
        assert!(!store.is_installed(&new));
    }

    #[test]
    fn lists_and_deletes_folders() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        std::fs::create_dir_all(dir.path().join("lama")).unwrap();
        std::fs::write(
            dir.path().join("lama").join("lama_fp32.onnx.part"),
            [0u8; 10],
        )
        .unwrap();
        std::fs::create_dir_all(dir.path().join("old-model")).unwrap();
        std::fs::write(dir.path().join("old-model").join("x.onnx"), [0u8; 4]).unwrap();
        let folders = store.folders();
        assert_eq!(folders.len(), 2);
        assert_eq!(folders[0].name, "lama");
        assert!(folders[0].spec.is_some() && !folders[0].installed);
        assert_eq!(folders[0].bytes, 10);
        assert!(folders[1].spec.is_none());
        assert_eq!(store.delete("old-model").unwrap(), 4);
        assert_eq!(store.delete("old-model").unwrap(), 0);
        assert!(store.delete("..").is_err());
        assert!(store.delete("../x").is_err());
        assert_eq!(store.folders().len(), 1);
    }
}
