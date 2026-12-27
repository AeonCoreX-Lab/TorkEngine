//! On-disk report queue: one JSON file per report (plus an
//! optional `.dmp` Tork minidump container beside it), written
//! atomically (temp file + rename) so a crash mid-write never
//! leaves a half-written report that looks complete.

use super::model::CrashReport;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A directory-backed queue of pending crash reports.
#[derive(Clone, Debug)]
pub struct ReportQueue {
    dir: PathBuf,
}

impl ReportQueue {
    /// Open (creating if needed) a queue directory.
    pub fn open(dir: impl AsRef<Path>) -> std::io::Result<Self> {
        fs::create_dir_all(dir.as_ref())?;
        Ok(Self { dir: dir.as_ref().to_path_buf() })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn file_name(report_id: &str) -> Option<String> {
        // Report ids become file names: reject anything that could
        // escape the queue directory.
        if report_id.is_empty()
            || report_id.contains('/')
            || report_id.contains('\\')
            || report_id.contains("..")
            || report_id.chars().any(|c| c.is_control())
        {
            return None;
        }
        Some(format!("{report_id}.json"))
    }

    /// Atomically enqueue a report. Returns the final path.
    pub fn enqueue(&self, report: &CrashReport) -> std::io::Result<PathBuf> {
        let name = Self::file_name(&report.report_id).ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "unsafe report_id")
        })?;
        self.enqueue_json(&name, &report.to_json())
    }

    /// Atomically enqueue pre-serialised JSON under a file name.
    pub fn enqueue_json(&self, file_name: &str, json: &str) -> std::io::Result<PathBuf> {
        self.enqueue_bytes(file_name, json.as_bytes())
    }

    /// Atomically enqueue raw bytes under a file name (used for
    /// the `.dmp` Tork minidump container beside the JSON report).
    pub fn enqueue_bytes(&self, file_name: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
        if file_name.contains('/') || file_name.contains('\\') || file_name.contains("..") {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "unsafe file name"));
        }
        let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp = self.dir.join(format!(".{file_name}.{}.{}.tmp", std::process::id(), n));
        let final_path = self.dir.join(file_name);
        {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(bytes)?;
            f.sync_all()?;
        }
        fs::rename(&tmp, &final_path)?;
        sync_dir(&self.dir);
        Ok(final_path)
    }

    /// Pending report files, oldest first (by file name, which for
    /// generated ids starts with the timestamp).
    pub fn pending(&self) -> std::io::Result<Vec<PathBuf>> {
        let mut out: Vec<PathBuf> = Vec::new();
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().to_string();
            if name.ends_with(".json") && !name.starts_with('.') {
                out.push(entry.path());
            }
        }
        out.sort();
        Ok(out)
    }

    /// Pending Tork minidump (`.dmp`) files, oldest first.
    pub fn pending_dumps(&self) -> std::io::Result<Vec<PathBuf>> {
        let mut out: Vec<PathBuf> = Vec::new();
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().to_string();
            if name.ends_with(".dmp") && !name.starts_with('.') {
                out.push(entry.path());
            }
        }
        out.sort();
        Ok(out)
    }

    pub fn pending_count(&self) -> usize {
        self.pending().map(|p| p.len()).unwrap_or(0)
    }

    pub fn read(&self, path: &Path) -> std::io::Result<String> {
        fs::read_to_string(path)
    }

    /// Acknowledge a report as uploaded: remove it from the queue.
    pub fn ack(&self, path: &Path) -> std::io::Result<()> {
        // Only delete inside our own directory.
        if path.parent() != Some(self.dir.as_path()) {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "path outside queue"));
        }
        fs::remove_file(path)
    }

    /// Drop oldest reports until at most `max_count` remain and the
    /// total size is at most `max_bytes` (0 = no byte limit).
    /// Returns how many were removed. Keeps a crash loop from
    /// filling the disk.
    pub fn prune(&self, max_count: usize, max_bytes: u64) -> std::io::Result<usize> {
        // Dumps count too, so a crash loop cannot fill the disk
        // with `.dmp` files while JSON reports are pruned.
        let mut files = self.pending()?;
        files.extend(self.pending_dumps()?);
        files.sort();
        let mut removed = 0;
        while files.len() > max_count {
            let oldest = files.remove(0);
            fs::remove_file(&oldest)?;
            removed += 1;
        }
        if max_bytes > 0 {
            loop {
                let total: u64 = files.iter().filter_map(|p| fs::metadata(p).ok()).map(|m| m.len()).sum();
                if total <= max_bytes || files.is_empty() {
                    break;
                }
                let oldest = files.remove(0);
                fs::remove_file(&oldest)?;
                removed += 1;
            }
        }
        Ok(removed)
    }
}

fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    {
        if let Ok(f) = fs::File::open(dir) {
            let _ = f.sync_all();
        }
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
    }
}
