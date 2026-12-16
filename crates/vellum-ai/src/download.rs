//! downloads a model's files, resuming where a cancelled or broken download stopped, and
//! checks every byte against the registry before the model counts as installed.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

use crate::checksum::{self, StreamHasher, Verdict};
use crate::error::AiError;
use crate::registry::{ModelFile, ModelSpec};
use crate::store::ModelStore;

/// a response body, and whether the server honoured the range asked for
pub struct Fetched {
    pub body: Box<dyn Read + Send>,
    /// true when the body starts at the requested offset; false means from the start
    pub resumed: bool,
}

/// where bytes come from. the app uses http; tests use memory.
pub trait Fetcher: Send + Sync {
    /// opens `url`, asking for the bytes from `from` on when it is above zero
    fn open(&self, url: &str, from: u64) -> Result<Fetched, AiError>;
}

/// plain https through ureq
pub struct HttpFetcher {
    agent: ureq::Agent,
}

impl HttpFetcher {
    pub fn new() -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(30)))
            .timeout_recv_response(Some(Duration::from_secs(60)))
            // a stalled connection fails after this, so a download never hangs for good.
            // there is no limit on the whole body: a big model on a slow line is fine.
            .timeout_per_read(Some(Duration::from_secs(60)))
            .user_agent(concat!("Vellum/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Self { agent }
    }
}

impl Default for HttpFetcher {
    fn default() -> Self {
        Self::new()
    }
}

impl Fetcher for HttpFetcher {
    fn open(&self, url: &str, from: u64) -> Result<Fetched, AiError> {
        let mut req = self.agent.get(url);
        if from > 0 {
            req = req.header("Range", format!("bytes={from}-"));
        }
        let res = req.call().map_err(|err| {
            AiError::Download(format!(
                "The model could not be downloaded ({err}). Check the internet connection and try again."
            ))
        })?;
        let resumed = from > 0 && res.status().as_u16() == 206;
        Ok(Fetched {
            body: Box::new(res.into_body().into_reader()),
            resumed,
        })
    }
}

/// downloads every file of `spec` that is not already there and verified. `progress` gets
/// the bytes done and the total, and returns false to cancel. a cancelled download keeps
/// its `.part` file so the next try resumes.
pub fn download(
    store: &ModelStore,
    spec: &ModelSpec,
    fetcher: &dyn Fetcher,
    mut progress: impl FnMut(u64, u64) -> bool,
) -> Result<(), AiError> {
    let total = spec.size();
    let dir = store.dir(spec);
    std::fs::create_dir_all(&dir)
        .map_err(|e| AiError::io("The model folder could not be made", &e))?;
    let mut done = 0u64;
    for file in spec.files {
        let path = store.file_path(spec, file);
        let verdict = checksum::verify(&path, file.size, file.sha256)
            .map_err(|e| AiError::io("A model file could not be read", &e))?;
        if verdict != Verdict::Good {
            if verdict != Verdict::Missing {
                let _ = std::fs::remove_file(&path);
            }
            fetch_file(store, spec, file, fetcher, done, total, &mut progress)?;
        }
        done += file.size;
        if !progress(done, total) {
            return Err(AiError::Cancelled);
        }
    }
    store
        .mark_verified(spec)
        .map_err(|e| AiError::io("The model could not be saved", &e))
}

fn fetch_file(
    store: &ModelStore,
    spec: &ModelSpec,
    file: &ModelFile,
    fetcher: &dyn Fetcher,
    base: u64,
    total: u64,
    progress: &mut impl FnMut(u64, u64) -> bool,
) -> Result<(), AiError> {
    let part = store.part_path(spec, file);
    let mut hasher = StreamHasher::new();
    let mut have = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    if have > file.size {
        let _ = std::fs::remove_file(&part);
        have = 0;
    }
    if have > 0 {
        // hash what is already there so the final check covers the whole file
        let resumed = checksum::hash_file(&part, |n| progress(base + n, total))
            .map_err(|e| AiError::io("A partial download could not be read", &e))?;
        match resumed {
            Some(h) => hasher = h,
            None => return Err(AiError::Cancelled),
        }
    }

    let mut out = if have == file.size {
        None
    } else {
        let fetched = fetcher.open(file.url, have)?;
        if have > 0 && !fetched.resumed {
            // the server sent the whole file, so start over
            have = 0;
            hasher = StreamHasher::new();
        }
        let handle = OpenOptions::new()
            .create(true)
            .write(true)
            .append(have > 0)
            .truncate(have == 0)
            .open(&part)
            .map_err(|e| AiError::io("The download could not be saved", &e))?;
        Some((fetched.body, handle))
    };

    if let Some((body, handle)) = out.as_mut() {
        copy(
            body,
            handle,
            &mut hasher,
            file,
            base,
            total,
            progress,
            &part,
        )?;
        handle
            .sync_all()
            .map_err(|e| AiError::io("The download could not be saved", &e))?;
    }
    drop(out);

    let fail = |err: AiError| {
        let _ = std::fs::remove_file(&part);
        Err(err)
    };
    if hasher.len() != file.size {
        return fail(AiError::WrongSize {
            file: file.name.to_owned(),
            expected: file.size,
            actual: hasher.len(),
        });
    }
    if !checksum::matches(&hasher.finish(), file.sha256) {
        return fail(AiError::Checksum {
            file: file.name.to_owned(),
        });
    }
    std::fs::rename(&part, store.file_path(spec, file))
        .map_err(|e| AiError::io("The model could not be saved", &e))
}

#[allow(clippy::too_many_arguments)]
fn copy(
    body: &mut Box<dyn Read + Send>,
    handle: &mut File,
    hasher: &mut StreamHasher,
    file: &ModelFile,
    base: u64,
    total: u64,
    progress: &mut impl FnMut(u64, u64) -> bool,
    part: &Path,
) -> Result<(), AiError> {
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = body.read(&mut buf).map_err(|err| {
            AiError::Download(format!(
                "The download stopped part way ({err}). Try again to carry on from where it stopped."
            ))
        })?;
        if n == 0 {
            return Ok(());
        }
        hasher.update(&buf[..n]);
        if hasher.len() > file.size {
            let _ = std::fs::remove_file(part);
            return Err(AiError::WrongSize {
                file: file.name.to_owned(),
                expected: file.size,
                actual: hasher.len(),
            });
        }
        handle
            .write_all(&buf[..n])
            .map_err(|e| AiError::io("The download could not be saved", &e))?;
        if !progress(base + hasher.len(), total) {
            let _ = handle.flush();
            return Err(AiError::Cancelled);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::io::Cursor;
    use std::sync::Mutex;

    use super::*;
    use crate::store::tests::fake_spec;

    /// serves bytes from memory, optionally ignoring ranges or failing part way
    #[derive(Default)]
    struct Memory {
        files: HashMap<String, Vec<u8>>,
        ignore_range: bool,
        /// cut the body off after this many bytes, as a dropped connection would
        cut_after: Option<usize>,
        calls: Mutex<Vec<(String, u64)>>,
    }

    /// hands out a few bytes per read, like a slow network, and can drop the line
    struct Trickle {
        inner: Cursor<Vec<u8>>,
        left: Option<usize>,
    }

    impl Read for Trickle {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let left = self.left.unwrap_or(usize::MAX);
            if left == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::ConnectionReset,
                    "reset",
                ));
            }
            let max = buf.len().min(left).min(8);
            let n = self.inner.read(&mut buf[..max])?;
            if let Some(left) = self.left.as_mut() {
                *left -= n;
            }
            Ok(n)
        }
    }

    impl Fetcher for Memory {
        fn open(&self, url: &str, from: u64) -> Result<Fetched, AiError> {
            self.calls.lock().unwrap().push((url.to_owned(), from));
            let data = self
                .files
                .get(url)
                .cloned()
                .ok_or_else(|| AiError::Download("404".into()))?;
            let (bytes, resumed) = if from > 0 && !self.ignore_range {
                (data[from as usize..].to_vec(), true)
            } else {
                (data, false)
            };
            let body = Box::new(Trickle {
                inner: Cursor::new(bytes),
                left: self.cut_after,
            });
            Ok(Fetched { body, resumed })
        }
    }

    const A: &[u8] = b"the graph of a tiny model";
    const B: &[u8] = b"and a much longer file full of weights, weights and more weights";

    fn memory(spec: &ModelSpec, a: &[u8], b: &[u8]) -> Memory {
        let mut files = HashMap::new();
        files.insert(spec.files[0].url.to_owned(), a.to_vec());
        files.insert(spec.files[1].url.to_owned(), b.to_vec());
        Memory {
            files,
            ..Memory::default()
        }
    }

    #[test]
    fn downloads_verifies_and_reports_progress() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let spec = fake_spec(A, B);
        let net = memory(&spec, A, B);
        let mut seen = Vec::new();
        download(&store, &spec, &net, |done, total| {
            seen.push((done, total));
            true
        })
        .unwrap();
        assert!(store.is_installed(&spec));
        assert_eq!(
            std::fs::read(store.file_path(&spec, &spec.files[1])).unwrap(),
            B
        );
        let total = (A.len() + B.len()) as u64;
        assert!(seen.windows(2).all(|w| w[0].0 <= w[1].0), "{seen:?}");
        assert_eq!(seen.last(), Some(&(total, total)));
        // no part files left behind
        assert!(!store.part_path(&spec, &spec.files[0]).exists());
    }

    #[test]
    fn a_wrong_checksum_deletes_the_file_and_installs_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let spec = fake_spec(A, B);
        let mut tampered = B.to_vec();
        tampered[3] ^= 1;
        let net = memory(&spec, A, &tampered);
        let err = download(&store, &spec, &net, |_, _| true).unwrap_err();
        assert_eq!(
            err,
            AiError::Checksum {
                file: "net.onnx_data".into()
            }
        );
        assert!(!store.is_installed(&spec));
        assert!(!store.file_path(&spec, &spec.files[1]).exists());
        assert!(!store.part_path(&spec, &spec.files[1]).exists());
        // the good first file is kept, so a retry only fetches the second
        assert!(store.file_path(&spec, &spec.files[0]).exists());
    }

    #[test]
    fn a_wrong_size_is_caught() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let spec = fake_spec(A, B);
        let mut longer = B.to_vec();
        longer.extend_from_slice(b"extra");
        let err = download(&store, &spec, &memory(&spec, A, &longer), |_, _| true).unwrap_err();
        assert!(matches!(err, AiError::WrongSize { .. }), "{err:?}");
        let short = &B[..10];
        let err = download(&store, &spec, &memory(&spec, A, short), |_, _| true).unwrap_err();
        assert!(
            matches!(err, AiError::WrongSize { actual: 10, .. }),
            "{err:?}"
        );
    }

    #[test]
    fn cancel_keeps_the_part_and_the_next_try_resumes() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let spec = fake_spec(A, B);
        let net = memory(&spec, A, B);
        let stop_at = A.len() as u64 + 1;
        let err = download(&store, &spec, &net, |done, _| done < stop_at).unwrap_err();
        assert_eq!(err, AiError::Cancelled);
        let part = store.part_path(&spec, &spec.files[1]);
        assert!(part.exists());
        let had = std::fs::metadata(&part).unwrap().len();
        assert!(had > 0);

        download(&store, &spec, &net, |_, _| true).unwrap();
        assert!(store.is_installed(&spec));
        let calls = net.calls.lock().unwrap();
        // the second file was asked for again from where it stopped
        assert_eq!(calls.last(), Some(&(spec.files[1].url.to_owned(), had)));
    }

    #[test]
    fn a_server_that_ignores_ranges_starts_over() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let spec = fake_spec(A, B);
        let file = &spec.files[1];
        std::fs::create_dir_all(store.dir(&spec)).unwrap();
        std::fs::write(store.part_path(&spec, file), &B[..20]).unwrap();
        let mut net = memory(&spec, A, B);
        net.ignore_range = true;
        download(&store, &spec, &net, |_, _| true).unwrap();
        assert_eq!(std::fs::read(store.file_path(&spec, file)).unwrap(), B);
    }

    #[test]
    fn a_dropped_connection_keeps_what_arrived() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let spec = fake_spec(A, B);
        let mut net = memory(&spec, A, B);
        net.cut_after = Some(12);
        let err = download(&store, &spec, &net, |_, _| true).unwrap_err();
        assert!(matches!(err, AiError::Download(_)), "{err:?}");
        assert_eq!(
            std::fs::metadata(store.part_path(&spec, &spec.files[0]))
                .unwrap()
                .len(),
            12
        );
        net.cut_after = None;
        download(&store, &spec, &net, |_, _| true).unwrap();
        assert!(store.is_installed(&spec));
    }

    #[test]
    fn a_corrupt_finished_file_is_fetched_again() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let spec = fake_spec(A, B);
        let net = memory(&spec, A, B);
        download(&store, &spec, &net, |_, _| true).unwrap();
        let mut bad = A.to_vec();
        bad[0] ^= 1;
        std::fs::write(store.file_path(&spec, &spec.files[0]), bad).unwrap();
        download(&store, &spec, &net, |_, _| true).unwrap();
        assert_eq!(
            std::fs::read(store.file_path(&spec, &spec.files[0])).unwrap(),
            A
        );
    }
}
