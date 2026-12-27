//! the `.vellum` container every kind of project is saved in.
//!
//! a `.vellum` file is a zip archive with a `manifest.json` and whatever binary files the
//! project needs. entries are stored rather than compressed, since pixels already are and a
//! plain manifest can be read and compared by other tools. unzipping one gives a folder
//! that opens just the same.
//!
//! the manifest says what `kind` of project it is. that comes first, so [`kind_of`] can
//! tell which workspace a file belongs to without reading all of it.

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use serde::de::{DeserializeOwned, Deserializer as _, IgnoredAny, MapAccess, Visitor};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub const MANIFEST: &str = "manifest.json";

/// writes a `.vellum` file under a temporary name and moves it into place at the end, so a
/// failed save never damages the file that was there
pub struct BundleWriter {
    path: PathBuf,
    partial: PathBuf,
    zip: Option<ZipWriter<BufWriter<File>>>,
}

impl BundleWriter {
    pub fn create(path: &Path) -> Result<Self, String> {
        let partial = path.with_extension("vellum-part");
        let file = File::create(&partial).map_err(|e| not_saved(path, &e))?;
        Ok(Self {
            path: path.to_path_buf(),
            partial,
            zip: Some(ZipWriter::new(BufWriter::new(file))),
        })
    }

    /// adds one file, eg `pixels/layer-3.bin`
    pub fn add(&mut self, name: &str, bytes: &[u8]) -> Result<(), String> {
        let Some(zip) = self.zip.as_mut() else {
            return Ok(());
        };
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Stored)
            .large_file(bytes.len() as u64 >= u64::from(u32::MAX));
        zip.start_file(name, options)
            .map_err(|e| not_saved(&self.path, &e))?;
        zip.write_all(bytes).map_err(|e| not_saved(&self.path, &e))
    }

    pub fn add_manifest(&mut self, manifest: &impl serde::Serialize) -> Result<(), String> {
        let bytes = serde_json::to_vec_pretty(manifest).map_err(|e| not_saved(&self.path, &e))?;
        self.add(MANIFEST, &bytes)
    }

    /// makes sure everything is on disk, then puts the file in place
    pub fn finish(mut self) -> Result<(), String> {
        let Some(zip) = self.zip.take() else {
            return Ok(());
        };
        let done = (|| {
            let file = zip.finish()?.into_inner().map_err(|e| e.into_error())?;
            file.sync_all()?;
            // windows cannot rename a file that is still open
            drop(file);
            std::fs::rename(&self.partial, &self.path)
        })();
        done.map_err(|e| {
            let _ = std::fs::remove_file(&self.partial);
            not_saved(&self.path, &e)
        })
    }
}

impl Drop for BundleWriter {
    /// a save that was given up leaves nothing behind
    fn drop(&mut self) {
        if let Some(zip) = self.zip.take() {
            drop(zip);
            let _ = std::fs::remove_file(&self.partial);
        }
    }
}

fn not_saved(path: &Path, why: &dyn std::fmt::Display) -> String {
    format!("{} could not be saved: {why}", path.display())
}

fn not_opened(path: &Path, why: &dyn std::fmt::Display) -> String {
    format!("{} could not be opened: {why}", path.display())
}

enum Contents {
    Zip(Mutex<ZipArchive<BufReader<File>>>),
    Folder,
}

/// an open `.vellum` file, or a folder unzipped from one
pub struct Bundle {
    path: PathBuf,
    contents: Contents,
}

impl Bundle {
    pub fn open(path: &Path) -> Result<Self, String> {
        let contents = if path.is_dir() {
            Contents::Folder
        } else {
            let file = File::open(path).map_err(|e| not_opened(path, &e))?;
            let zip = ZipArchive::new(BufReader::new(file)).map_err(|e| not_opened(path, &e))?;
            Contents::Zip(Mutex::new(zip))
        };
        Ok(Self {
            path: path.to_path_buf(),
            contents,
        })
    }

    pub fn read(&self, name: &str) -> io::Result<Vec<u8>> {
        self.reading(name, |from| {
            let mut out = Vec::new();
            from.read_to_end(&mut out)?;
            Ok(out)
        })
    }

    pub fn manifest<T: DeserializeOwned>(&self) -> Result<T, String> {
        let bytes = self
            .read(MANIFEST)
            .map_err(|e| not_opened(&self.path, &e))?;
        serde_json::from_slice(&bytes).map_err(|e| not_opened(&self.path, &e))
    }

    fn reading<R>(
        &self,
        name: &str,
        f: impl FnOnce(&mut dyn Read) -> io::Result<R>,
    ) -> io::Result<R> {
        match &self.contents {
            Contents::Folder => f(&mut File::open(self.path.join(name))?),
            Contents::Zip(zip) => {
                let mut zip = zip.lock();
                let mut entry = zip
                    .by_name(name)
                    .map_err(|e| io::Error::new(io::ErrorKind::NotFound, e.to_string()))?;
                f(&mut entry)
            }
        }
    }
}

/// what kind of project a `.vellum` file holds, eg `image`. reads no further than it has
/// to, so it is quick on big projects too.
pub fn kind_of(path: &Path) -> Option<String> {
    struct Kind<'a>(&'a mut Option<String>);
    impl<'de> Visitor<'de> for Kind<'_> {
        type Value = ();
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a project manifest")
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
            while let Some(key) = map.next_key::<String>()? {
                if key == "kind" {
                    *self.0 = Some(map.next_value()?);
                    return Ok(());
                }
                map.next_value::<IgnoredAny>()?;
            }
            Ok(())
        }
    }
    let mut kind = None;
    let bundle = Bundle::open(path).ok()?;
    let read = bundle.reading(MANIFEST, |from| {
        let mut json = serde_json::Deserializer::from_reader(BufReader::new(from));
        // stopping half way counts as an error to the parser, but the kind is in hand
        let _ = json.deserialize_map(Kind(&mut kind));
        Ok(())
    });
    read.ok().and(kind)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn write(path: &Path, manifest: serde_json::Value) {
        let mut w = BundleWriter::create(path).unwrap();
        w.add("data/one.bin", &[1, 2, 3]).unwrap();
        w.add_manifest(&manifest).unwrap();
        w.finish().unwrap();
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn files_come_back_from_a_file_and_from_a_folder() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.vellum");
        write(&path, json!({ "kind": "image", "size": 3 }));
        let folder = dir.path().join("unzipped");
        std::fs::create_dir_all(folder.join("data")).unwrap();
        for name in [MANIFEST, "data/one.bin"] {
            std::fs::write(
                folder.join(name),
                Bundle::open(&path).unwrap().read(name).unwrap(),
            )
            .unwrap();
        }
        for path in [&path, &folder] {
            let b = Bundle::open(path).unwrap();
            assert_eq!(b.read("data/one.bin").unwrap(), [1, 2, 3]);
            assert_eq!(b.manifest::<serde_json::Value>().unwrap()["size"], 3);
            assert_eq!(b.read("none").unwrap_err().kind(), io::ErrorKind::NotFound);
            assert_eq!(kind_of(path).as_deref(), Some("image"));
        }
    }

    #[test]
    fn a_save_that_is_given_up_leaves_the_old_file_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.vellum");
        write(&path, json!({ "kind": "image" }));
        let mut w = BundleWriter::create(&path).unwrap();
        w.add(MANIFEST, b"{}").unwrap();
        drop(w);
        assert_eq!(names(dir.path()), ["a.vellum"]);
        assert_eq!(kind_of(&path).as_deref(), Some("image"));
        let err = BundleWriter::create(&dir.path().join("no/such/folder.vellum")).err();
        assert!(err.unwrap().contains("could not be saved"));
    }

    #[test]
    fn the_kind_is_found_wherever_it_is_and_junk_has_none() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.vellum");
        // json maps are written in order of name here, so other keys come first
        write(
            &path,
            json!({ "a": [1, { "kind": "no" }], "kind": "timeline", "z": 1 }),
        );
        assert_eq!(kind_of(&path).as_deref(), Some("timeline"));
        write(&path, json!({ "a": 1 }));
        assert_eq!(kind_of(&path), None);
        std::fs::write(&path, b"not a zip").unwrap();
        assert_eq!(kind_of(&path), None);
        assert_eq!(kind_of(&dir.path().join("missing.vellum")), None);
    }
}
