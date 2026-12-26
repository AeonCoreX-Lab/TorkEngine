//! Hot-reload watcher: content-hash gated change detection.
//!
//! Quirrel advertises modules with hot reload; the host side of
//! that is deciding *what actually changed*. A file counts as
//! changed only when its content hash differs — an mtime touch
//! with identical bytes (the common editor save pattern) does not
//! trigger a reload. `observe` is the injectable core; `poll_fs`
//! feeds it from disk.

use crate::error::{Error, Result};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Rotate-xor-multiply content hash (own implementation,
/// deterministic across runs and platforms; not cryptographic —
/// it only gates reloads).
pub fn content_hash(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0x9e37_79b9_7f4a_7c15 ^ (bytes.len() as u64);
    for &b in bytes {
        hash = hash.rotate_left(5) ^ u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3_9e37);
    }
    hash ^ (hash >> 29)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Modified,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    pub path: String,
    pub kind: ChangeKind,
    pub hash: u64,
}

#[derive(Debug, Clone, Copy)]
struct Stamp {
    hash: u64,
    mtime_nanos: u128,
    len: u64,
}

#[derive(Debug, Default)]
pub struct HotReloadWatcher {
    tracked: BTreeMap<String, Stamp>,
}

impl HotReloadWatcher {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn tracked_count(&self) -> usize {
        self.tracked.len()
    }
    pub fn hash_of(&self, path: &str) -> Option<u64> {
        self.tracked.get(path).map(|s| s.hash)
    }
    pub fn mtime_of(&self, path: &str) -> Option<u128> {
        self.tracked.get(path).map(|s| s.mtime_nanos)
    }

    /// Record one observation; returns a change event if the
    /// content is new or different from the last observation.
    pub fn observe(&mut self, path: &str, content: &[u8], mtime_nanos: u128) -> Option<FileChange> {
        let hash = content_hash(content);
        let stamp = Stamp { hash, mtime_nanos, len: content.len() as u64 };
        match self.tracked.insert(path.to_string(), stamp) {
            None => Some(FileChange { path: path.into(), kind: ChangeKind::Added, hash }),
            Some(old) if old.hash != hash || old.len != stamp.len => {
                Some(FileChange { path: path.into(), kind: ChangeKind::Modified, hash })
            }
            Some(_) => None, // mtime-only touch: no reload
        }
    }

    pub fn forget(&mut self, path: &str) -> Option<FileChange> {
        self.tracked
            .remove(path)
            .map(|s| FileChange { path: path.into(), kind: ChangeKind::Removed, hash: s.hash })
    }

    /// Poll real files under `root`. Missing tracked files report
    /// `Removed`; unreadable files are an error, not a silent skip.
    pub fn poll_fs(&mut self, root: &Path, relative_sources: &[String]) -> Result<Vec<FileChange>> {
        let mut changes = Vec::new();
        for rel in relative_sources {
            let full: PathBuf = root.join(rel);
            match std::fs::read(&full) {
                Ok(bytes) => {
                    let mtime = std::fs::metadata(&full)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                        .map(|d| d.as_nanos())
                        .unwrap_or(0);
                    if let Some(c) = self.observe(rel, &bytes, mtime) {
                        changes.push(c);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    if let Some(c) = self.forget(rel) {
                        changes.push(c);
                    }
                }
                Err(e) => return Err(Error::Io(format!("{}: {e}", full.display()))),
            }
        }
        Ok(changes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_gated_changes() {
        let mut w = HotReloadWatcher::new();
        assert_eq!(w.observe("main.nut", b"a", 1).unwrap().kind, ChangeKind::Added);
        assert!(w.observe("main.nut", b"a", 999).is_none()); // touch only
        assert_eq!(w.observe("main.nut", b"b", 1000).unwrap().kind, ChangeKind::Modified);
        assert_eq!(w.forget("main.nut").unwrap().kind, ChangeKind::Removed);
        assert!(w.forget("main.nut").is_none());
        assert_ne!(content_hash(b"a"), content_hash(b"b"));
        assert_ne!(content_hash(b"ab"), content_hash(b"ba"));
    }

    #[test]
    fn poll_real_fs() {
        let dir = std::env::temp_dir().join(format!("tork_quirrel_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("main.nut"), b"// v1").unwrap();
        let mut w = HotReloadWatcher::new();
        let sources = vec!["main.nut".to_string()];
        assert_eq!(w.poll_fs(&dir, &sources).unwrap().len(), 1);
        assert!(w.poll_fs(&dir, &sources).unwrap().is_empty());
        std::fs::write(dir.join("main.nut"), b"// v2").unwrap();
        assert_eq!(w.poll_fs(&dir, &sources).unwrap()[0].kind, ChangeKind::Modified);
        std::fs::remove_file(dir.join("main.nut")).unwrap();
        assert_eq!(w.poll_fs(&dir, &sources).unwrap()[0].kind, ChangeKind::Removed);
        let _ = std::fs::remove_dir(&dir);
    }
}
