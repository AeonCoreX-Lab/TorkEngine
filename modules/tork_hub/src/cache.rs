//! Offline module cache: a content-addressed store keyed by the
//! artifact SHA-256. Once a module pack has been downloaded and
//! verified, later projects resolve and install it with no
//! network. Anything read back out is re-verified against its
//! key, so a corrupted or tampered cache entry is detected
//! instead of installed.

use crate::manifest::Manifest;
use crate::resolver::Index;
use crate::sha256::{digest_matches, sha256_hex};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub enum CacheError {
    Io(io::Error),
    ChecksumMismatch { expected: String, actual: String },
    InvalidDigest(String),
}

impl std::fmt::Display for CacheError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CacheError::Io(e) => write!(f, "cache io error: {e}"),
            CacheError::ChecksumMismatch { expected, actual } => {
                write!(f, "checksum mismatch: expected {expected}, got {actual}")
            }
            CacheError::InvalidDigest(d) => write!(f, "invalid sha256 digest '{d}'"),
        }
    }
}
impl std::error::Error for CacheError {}
impl From<io::Error> for CacheError {
    fn from(e: io::Error) -> Self {
        CacheError::Io(e)
    }
}

#[derive(Clone, Debug)]
pub struct Cache {
    root: PathBuf,
}

impl Cache {
    pub fn open(root: impl Into<PathBuf>) -> Result<Self, CacheError> {
        let root = root.into();
        fs::create_dir_all(root.join("artifacts"))?;
        fs::create_dir_all(root.join("manifests"))?;
        Ok(Self { root })
    }

    fn artifact_path(&self, digest: &str) -> Result<PathBuf, CacheError> {
        if digest.len() != 64 || !digest.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(CacheError::InvalidDigest(digest.to_string()));
        }
        let digest = digest.to_ascii_lowercase();
        Ok(self.root.join("artifacts").join(&digest[..2]).join(&digest))
    }

    /// Store artifact bytes under their digest. When
    /// `expected_digest` is given (from the manifest/lockfile) the
    /// bytes must match it or nothing is stored.
    pub fn put(&self, bytes: &[u8], expected_digest: Option<&str>) -> Result<String, CacheError> {
        let digest = sha256_hex(bytes);
        if let Some(expected) = expected_digest {
            if !digest_matches(expected, bytes) {
                return Err(CacheError::ChecksumMismatch {
                    expected: expected.to_ascii_lowercase(),
                    actual: digest,
                });
            }
        }
        let path = self.artifact_path(&digest)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        if !path.exists() {
            let tmp = path.with_extension("tmp");
            fs::write(&tmp, bytes)?;
            fs::rename(&tmp, &path)?;
        }
        Ok(digest)
    }

    pub fn contains(&self, digest: &str) -> bool {
        self.artifact_path(digest).map(|p| p.exists()).unwrap_or(false)
    }

    /// Read an artifact back, re-verifying its contents against
    /// the digest key. Returns `Ok(None)` when not cached.
    pub fn get(&self, digest: &str) -> Result<Option<Vec<u8>>, CacheError> {
        let path = self.artifact_path(digest)?;
        if !path.exists() {
            return Ok(None);
        }
        let bytes = fs::read(&path)?;
        if !digest_matches(digest, &bytes) {
            return Err(CacheError::ChecksumMismatch {
                expected: digest.to_ascii_lowercase(),
                actual: sha256_hex(&bytes),
            });
        }
        Ok(Some(bytes))
    }

    /// Remember a manifest so offline resolution knows the module
    /// exists even before its artifact is fetched.
    pub fn put_manifest(&self, manifest: &Manifest) -> Result<(), CacheError> {
        let path = self
            .root
            .join("manifests")
            .join(format!("{}-{}.toml", manifest.name, manifest.version));
        fs::write(path, manifest.to_toml())?;
        Ok(())
    }

    /// Build a resolver index from every cached manifest. Corrupt
    /// entries are skipped and reported by name in the second
    /// return value rather than failing the whole index.
    pub fn index(&self) -> Result<(Index, Vec<String>), CacheError> {
        let mut index = Index::new();
        let mut skipped = Vec::new();
        let dir = self.root.join("manifests");
        if dir.exists() {
            for entry in fs::read_dir(&dir)? {
                let entry = entry?;
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("toml") {
                    continue;
                }
                let text = fs::read_to_string(&path)?;
                match Manifest::parse(&text) {
                    Ok(m) => index.add(m),
                    Err(_) => skipped.push(path.display().to_string()),
                }
            }
        }
        Ok((index, skipped))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
}
