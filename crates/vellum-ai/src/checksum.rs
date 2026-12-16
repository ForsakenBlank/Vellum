//! sha256 checks for downloaded models

use std::fs::File;
use std::io::Read;
use std::path::Path;

use sha2::{Digest, Sha256};

/// true for 64 lowercase hex digits
pub fn is_sha256_hex(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// lowercase hex of a digest
pub fn to_hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
}

/// compares a computed hash with the expected one, ignoring case
pub fn matches(actual: &str, expected: &str) -> bool {
    actual.eq_ignore_ascii_case(expected)
}

/// hashes bytes as they stream past, so a download is checked without reading it twice
#[derive(Default, Clone)]
pub struct StreamHasher {
    hasher: Sha256,
    len: u64,
}

impl StreamHasher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn update(&mut self, bytes: &[u8]) {
        self.hasher.update(bytes);
        self.len += bytes.len() as u64;
    }

    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn finish(self) -> String {
        to_hex(&self.hasher.finalize())
    }
}

/// hashes a file in chunks. `keep_going` is asked after each chunk with the bytes done so
/// far; returning false stops early with `None`.
pub fn hash_file(
    path: &Path,
    mut keep_going: impl FnMut(u64) -> bool,
) -> std::io::Result<Option<StreamHasher>> {
    let mut file = File::open(path)?;
    let mut hasher = StreamHasher::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            return Ok(Some(hasher));
        }
        hasher.update(&buf[..n]);
        if !keep_going(hasher.len()) {
            return Ok(None);
        }
    }
}

/// how a file on disk compares with what the registry expects
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Good,
    Missing,
    WrongSize { actual: u64 },
    WrongHash { actual: String },
}

/// checks size first, which is free, then the hash
pub fn verify(path: &Path, size: u64, sha256: &str) -> std::io::Result<Verdict> {
    let actual = match std::fs::metadata(path) {
        Ok(meta) => meta.len(),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Verdict::Missing),
        Err(err) => return Err(err),
    };
    if actual != size {
        return Ok(Verdict::WrongSize { actual });
    }
    let Some(hasher) = hash_file(path, |_| true)? else {
        return Ok(Verdict::Missing);
    };
    let hash = hasher.finish();
    Ok(if matches(&hash, sha256) {
        Verdict::Good
    } else {
        Verdict::WrongHash { actual: hash }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // sha256 of "abc", from fips 180-2
    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    const EMPTY: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    #[test]
    fn known_vectors() {
        let mut h = StreamHasher::new();
        assert!(h.is_empty());
        h.update(b"abc");
        assert_eq!(h.len(), 3);
        assert_eq!(h.finish(), ABC);
        assert_eq!(StreamHasher::new().finish(), EMPTY);
    }

    #[test]
    fn chunks_hash_the_same_as_one_piece() {
        let data: Vec<u8> = (0..10_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let mut whole = StreamHasher::new();
        whole.update(&data);
        let mut parts = StreamHasher::new();
        for chunk in data.chunks(333) {
            parts.update(chunk);
        }
        assert_eq!(whole.finish(), parts.finish());
    }

    #[test]
    fn hex_checks() {
        assert!(is_sha256_hex(ABC));
        assert!(!is_sha256_hex(&ABC.to_uppercase()));
        assert!(!is_sha256_hex(&ABC[1..]));
        assert!(!is_sha256_hex(&format!("{}g", &ABC[1..])));
        assert!(matches(&ABC.to_uppercase(), ABC));
        assert_eq!(to_hex(&[0, 15, 255]), "000fff");
    }

    #[test]
    fn verify_reports_each_way_a_file_can_be_wrong() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("m.onnx");
        assert_eq!(verify(&path, 3, ABC).unwrap(), Verdict::Missing);
        std::fs::write(&path, b"abc").unwrap();
        assert_eq!(verify(&path, 3, ABC).unwrap(), Verdict::Good);
        assert_eq!(
            verify(&path, 4, ABC).unwrap(),
            Verdict::WrongSize { actual: 3 }
        );
        std::fs::write(&path, b"abd").unwrap();
        assert!(matches!(
            verify(&path, 3, ABC).unwrap(),
            Verdict::WrongHash { .. }
        ));
    }

    #[test]
    fn hashing_a_file_can_stop_early() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big");
        std::fs::write(&path, vec![1u8; 3 << 20]).unwrap();
        let mut calls = 0;
        let out = hash_file(&path, |_| {
            calls += 1;
            false
        })
        .unwrap();
        assert!(out.is_none());
        assert_eq!(calls, 1);
    }
}
