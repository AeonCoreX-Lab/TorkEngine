//! Tork minidump container: a structured binary crash snapshot
//! written next to the JSON report in the on-disk queue.
//!
//! Format (little-endian), own design:
//!   magic "TORKDMP1" | u32 version (=1) | u64 timestamp_unix_ms
//!   | u32 section_count
//!   per section: u32 section_type | u32 payload_len | payload
//!   trailer: u32 CRC-32 (IEEE 802.3, as in RFC 1952) over all
//!   preceding bytes.
//! Section payloads are UTF-8 text lines with `\`, tab, CR and
//! LF escaped, so a dump stays inspectable with `strings` while
//! still parsing exactly. Unknown section types are skipped by
//! the parser, so newer writers can add sections without
//! breaking older readers (same-version readers).
//!
//! Honest naming: this is the **Tork minidump container**. It is
//! NOT a Microsoft MDMP minidump and is not readable by
//! WinDbg/`minidump_stackwalk`; it carries no register context,
//! no memory regions and no native stack unwinding. It captures
//! what a Rust panic hook can know in-process: build/module/
//! version info, panic message + location, breadcrumbs, thread
//! list, tags, and backtrace *text* when std can produce it.
//! Native crashes (segfault, abort, GPU fault, OOM kill) still
//! produce no dump — that needs an out-of-process handler,
//! which this module does not implement.
//!
//! Own implementation, zero dependencies.

use super::breadcrumbs::Breadcrumb;
use super::model::{CrashReport, ModuleInfo, ThreadInfo};
use super::queue::ReportQueue;
use std::fmt;
use std::path::PathBuf;

pub const MAGIC: &[u8; 8] = b"TORKDMP1";
pub const VERSION: u32 = 1;

mod section {
    pub const META: u32 = 1;
    pub const PANIC: u32 = 2;
    pub const BACKTRACE: u32 = 3;
    pub const BREADCRUMBS: u32 = 4;
    pub const THREADS: u32 = 5;
    pub const MODULES: u32 = 6;
    pub const TAGS: u32 = 7;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MinidumpError {
    BadMagic,
    UnsupportedVersion(u32),
    Truncated,
    /// CRC-32 trailer does not match the contents.
    BadCrc,
    BadUtf8,
    DuplicateSection(u32),
    MalformedSection(u32),
}

impl fmt::Display for MinidumpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MinidumpError::BadMagic => write!(f, "not a Tork minidump container"),
            MinidumpError::UnsupportedVersion(v) => {
                write!(f, "unsupported Tork minidump version {v}")
            }
            MinidumpError::Truncated => write!(f, "minidump is truncated"),
            MinidumpError::BadCrc => write!(f, "minidump CRC mismatch (corrupt)"),
            MinidumpError::BadUtf8 => write!(f, "minidump section is not valid UTF-8"),
            MinidumpError::DuplicateSection(t) => {
                write!(f, "duplicate minidump section type {t}")
            }
            MinidumpError::MalformedSection(t) => {
                write!(f, "malformed minidump section type {t}")
            }
        }
    }
}
impl std::error::Error for MinidumpError {}

/// One parsed (or to-be-written) Tork minidump.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Minidump {
    pub version: u32,
    pub timestamp_unix_ms: u64,
    pub report_id: String,
    pub app_name: String,
    pub app_version: String,
    pub build_id: String,
    pub channel: String,
    pub engine_version: String,
    pub os: String,
    pub arch: String,
    pub panic_message: String,
    pub panic_file: Option<String>,
    pub panic_line: Option<u32>,
    pub panic_column: Option<u32>,
    pub panic_thread_name: Option<String>,
    /// Backtrace text as captured (may be empty or an
    /// "unsupported" note depending on platform/build).
    pub backtrace: String,
    pub breadcrumbs: Vec<Breadcrumb>,
    pub threads: Vec<ThreadInfo>,
    pub modules: Vec<ModuleInfo>,
    pub tags: Vec<(String, String)>,
}

/// Capture backtrace text via std. `force_capture` ignores the
/// `RUST_BACKTRACE` env setting, but frames still depend on
/// platform support and debug info in the binary: stripped
/// release builds may yield few or no symbol names. The text is
/// stored verbatim; this crate does no symbolication.
pub fn capture_backtrace_text() -> String {
    format!("{}", std::backtrace::Backtrace::force_capture())
}

impl Minidump {
    /// Build a dump from a crash report. Pass
    /// `Some(capture_backtrace_text())` from the panic hook, or
    /// `None` when no backtrace is available.
    pub fn from_report(report: &CrashReport, backtrace: Option<String>) -> Self {
        Self {
            version: VERSION,
            timestamp_unix_ms: report.timestamp_unix_ms,
            report_id: report.report_id.clone(),
            app_name: report.build.app_name.clone(),
            app_version: report.build.app_version.clone(),
            build_id: report.build.build_id.clone(),
            channel: report.build.channel.clone(),
            engine_version: report.build.engine_version.clone(),
            os: report.build.os.clone(),
            arch: report.build.arch.clone(),
            panic_message: report.panic.message.clone(),
            panic_file: report.panic.file.clone(),
            panic_line: report.panic.line,
            panic_column: report.panic.column,
            panic_thread_name: report.panic.thread_name.clone(),
            backtrace: backtrace.unwrap_or_default(),
            breadcrumbs: report.breadcrumbs.clone(),
            threads: report.threads.clone(),
            modules: report.modules.clone(),
            tags: report.tags.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        }
    }

    /// Serialise to the container format described in the module
    /// docs.
    pub fn to_bytes(&self) -> Vec<u8> {
        let meta = [
            ("report_id", self.report_id.as_str()),
            ("app_name", self.app_name.as_str()),
            ("app_version", self.app_version.as_str()),
            ("build_id", self.build_id.as_str()),
            ("channel", self.channel.as_str()),
            ("engine_version", self.engine_version.as_str()),
            ("os", self.os.as_str()),
            ("arch", self.arch.as_str()),
        ]
        .iter()
        .map(|(k, v)| format!("{k}={}", escape(v)))
        .collect::<Vec<_>>()
        .join("\n");

        let panic = [
            format!("message={}", escape(&self.panic_message)),
            format!("file={}", escape(self.panic_file.as_deref().unwrap_or(""))),
            format!(
                "line={}",
                self.panic_line.map(|l| l.to_string()).unwrap_or_default()
            ),
            format!(
                "column={}",
                self.panic_column.map(|c| c.to_string()).unwrap_or_default()
            ),
            format!(
                "thread_name={}",
                escape(self.panic_thread_name.as_deref().unwrap_or(""))
            ),
        ]
        .join("\n");

        let breadcrumbs = self
            .breadcrumbs
            .iter()
            .map(|c| {
                format!(
                    "{}\t{}\t{}\t{}",
                    c.timestamp_unix_ms,
                    escape(&c.category),
                    escape(&c.level),
                    escape(&c.message)
                )
            })
            .collect::<Vec<_>>()
            .join("\n");

        let mut thread_lines: Vec<String> = Vec::new();
        for t in &self.threads {
            thread_lines.push(format!(
                "thread\t{}\t{}\t{}",
                escape(&t.name),
                escape(&t.id),
                if t.crashed { 1 } else { 0 }
            ));
            for frame in &t.frames {
                thread_lines.push(format!("frame\t{}", escape(frame)));
            }
        }
        let threads = thread_lines.join("\n");

        let modules = self
            .modules
            .iter()
            .map(|m| {
                format!("{}\t{}\t{}", escape(&m.name), escape(&m.version), escape(&m.path))
            })
            .collect::<Vec<_>>()
            .join("\n");

        let tags = self
            .tags
            .iter()
            .map(|(k, v)| format!("{}\t{}", escape(k), escape(v)))
            .collect::<Vec<_>>()
            .join("\n");

        let sections: [(u32, &str); 7] = [
            (section::META, &meta),
            (section::PANIC, &panic),
            (section::BACKTRACE, &self.backtrace),
            (section::BREADCRUMBS, &breadcrumbs),
            (section::THREADS, &threads),
            (section::MODULES, &modules),
            (section::TAGS, &tags),
        ];

        let mut out = Vec::new();
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&self.timestamp_unix_ms.to_le_bytes());
        out.extend_from_slice(&(sections.len() as u32).to_le_bytes());
        for (kind, payload) in sections {
            out.extend_from_slice(&kind.to_le_bytes());
            out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            out.extend_from_slice(payload.as_bytes());
        }
        let crc = crc32(&out);
        out.extend_from_slice(&crc.to_le_bytes());
        out
    }

    /// Parse a container produced by [`Minidump::to_bytes`].
    /// Verifies magic, version, section bounds and the CRC-32
    /// trailer; unknown section types are skipped.
    pub fn parse(bytes: &[u8]) -> Result<Self, MinidumpError> {
        // Header (8+4+8+4) + CRC trailer (4) is the minimum.
        if bytes.len() < 28 {
            return Err(MinidumpError::Truncated);
        }
        if &bytes[..8] != MAGIC {
            return Err(MinidumpError::BadMagic);
        }
        let version = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
        if version != VERSION {
            return Err(MinidumpError::UnsupportedVersion(version));
        }
        let timestamp_unix_ms = u64::from_le_bytes(bytes[12..20].try_into().unwrap());
        let section_count = u32::from_le_bytes(bytes[20..24].try_into().unwrap()) as usize;

        // Structural pass first so a cut file reports Truncated,
        // not a CRC mismatch against whatever bytes remain.
        let body_end = bytes.len() - 4;
        let mut pos = 24usize;
        let mut raw_sections: Vec<(u32, &[u8])> = Vec::with_capacity(section_count.min(1024));
        for _ in 0..section_count {
            if pos + 8 > body_end {
                return Err(MinidumpError::Truncated);
            }
            let kind = u32::from_le_bytes(bytes[pos..pos + 4].try_into().unwrap());
            let len = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
            pos += 8;
            if pos + len > body_end {
                return Err(MinidumpError::Truncated);
            }
            raw_sections.push((kind, &bytes[pos..pos + len]));
            pos += len;
        }
        if pos != body_end {
            return Err(MinidumpError::Truncated);
        }
        let stored_crc = u32::from_le_bytes(bytes[body_end..].try_into().unwrap());
        if crc32(&bytes[..body_end]) != stored_crc {
            return Err(MinidumpError::BadCrc);
        }

        let mut dump = Minidump { version, timestamp_unix_ms, ..Self::default() };
        let mut seen: Vec<u32> = Vec::new();
        for (kind, payload) in raw_sections {
            let known = matches!(
                kind,
                section::META
                    | section::PANIC
                    | section::BACKTRACE
                    | section::BREADCRUMBS
                    | section::THREADS
                    | section::MODULES
                    | section::TAGS
            );
            if !known {
                continue; // forward compatibility
            }
            if seen.contains(&kind) {
                return Err(MinidumpError::DuplicateSection(kind));
            }
            seen.push(kind);
            let text = std::str::from_utf8(payload).map_err(|_| MinidumpError::BadUtf8)?;
            match kind {
                section::META => {
                    for (k, v) in parse_key_values(text) {
                        match k.as_str() {
                            "report_id" => dump.report_id = v,
                            "app_name" => dump.app_name = v,
                            "app_version" => dump.app_version = v,
                            "build_id" => dump.build_id = v,
                            "channel" => dump.channel = v,
                            "engine_version" => dump.engine_version = v,
                            "os" => dump.os = v,
                            "arch" => dump.arch = v,
                            _ => {} // unknown meta keys ignored
                        }
                    }
                }
                section::PANIC => {
                    for (k, v) in parse_key_values(text) {
                        match k.as_str() {
                            "message" => dump.panic_message = v,
                            "file" => dump.panic_file = empty_none(v),
                            "line" => dump.panic_line = parse_opt_u32(&v, kind)?,
                            "column" => dump.panic_column = parse_opt_u32(&v, kind)?,
                            "thread_name" => dump.panic_thread_name = empty_none(v),
                            _ => {}
                        }
                    }
                }
                section::BACKTRACE => dump.backtrace = text.to_string(),
                section::BREADCRUMBS => {
                    for line in text.lines().filter(|l| !l.is_empty()) {
                        let fields: Vec<&str> = line.split('\t').collect();
                        if fields.len() != 4 {
                            return Err(MinidumpError::MalformedSection(kind));
                        }
                        let ts: u64 = fields[0]
                            .parse()
                            .map_err(|_| MinidumpError::MalformedSection(kind))?;
                        dump.breadcrumbs.push(Breadcrumb {
                            timestamp_unix_ms: ts,
                            category: unescape(fields[1]),
                            level: unescape(fields[2]),
                            message: unescape(fields[3]),
                        });
                    }
                }
                section::THREADS => {
                    for line in text.lines().filter(|l| !l.is_empty()) {
                        let fields: Vec<&str> = line.split('\t').collect();
                        match fields.first().copied() {
                            Some("thread") if fields.len() == 4 => {
                                dump.threads.push(ThreadInfo {
                                    name: unescape(fields[1]),
                                    id: unescape(fields[2]),
                                    crashed: fields[3] == "1",
                                    frames: Vec::new(),
                                });
                            }
                            Some("frame") if fields.len() == 2 => {
                                match dump.threads.last_mut() {
                                    Some(t) => t.frames.push(unescape(fields[1])),
                                    None => {
                                        return Err(MinidumpError::MalformedSection(kind))
                                    }
                                }
                            }
                            _ => return Err(MinidumpError::MalformedSection(kind)),
                        }
                    }
                }
                section::MODULES => {
                    for line in text.lines().filter(|l| !l.is_empty()) {
                        let fields: Vec<&str> = line.split('\t').collect();
                        if fields.len() != 3 {
                            return Err(MinidumpError::MalformedSection(kind));
                        }
                        dump.modules.push(ModuleInfo {
                            name: unescape(fields[0]),
                            version: unescape(fields[1]),
                            path: unescape(fields[2]),
                        });
                    }
                }
                section::TAGS => {
                    for line in text.lines().filter(|l| !l.is_empty()) {
                        let fields: Vec<&str> = line.split('\t').collect();
                        if fields.len() != 2 {
                            return Err(MinidumpError::MalformedSection(kind));
                        }
                        dump.tags.push((unescape(fields[0]), unescape(fields[1])));
                    }
                }
                _ => unreachable!("known section kinds handled above"),
            }
        }
        Ok(dump)
    }

    /// Queue file name for this dump: `<report_id>.dmp`, beside
    /// the `<report_id>.json` report in the same queue directory.
    pub fn file_name(&self) -> String {
        format!("{}.dmp", self.report_id)
    }

    /// Atomically write this dump into the report queue
    /// directory (same temp-file + rename discipline as JSON
    /// reports). Returns the final path.
    pub fn write_to_queue(&self, queue: &ReportQueue) -> std::io::Result<PathBuf> {
        queue.enqueue_bytes(&self.file_name(), &self.to_bytes())
    }
}

fn empty_none(v: String) -> Option<String> {
    if v.is_empty() {
        None
    } else {
        Some(v)
    }
}

fn parse_opt_u32(v: &str, section_kind: u32) -> Result<Option<u32>, MinidumpError> {
    if v.is_empty() {
        Ok(None)
    } else {
        v.parse::<u32>()
            .map(Some)
            .map_err(|_| MinidumpError::MalformedSection(section_kind))
    }
}

fn parse_key_values(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter(|l| !l.is_empty())
        .filter_map(|line| {
            line.split_once('=').map(|(k, v)| (k.to_string(), unescape(v)))
        })
        .collect()
}

/// Escape the four characters that would break the line/tab
/// section structure. Everything else (including `=` and
/// Unicode) passes through verbatim.
fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// CRC-32 (IEEE 802.3 polynomial, reflected — the RFC 1952 /
/// gzip variant). Integrity check against corruption, not a
/// MAC: anyone can recompute it.
pub fn crc32(data: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0u32; 256];
        let mut i = 0;
        while i < 256 {
            let mut crc = i as u32;
            let mut bit = 0;
            while bit < 8 {
                crc = if crc & 1 != 0 { 0xedb8_8320 ^ (crc >> 1) } else { crc >> 1 };
                bit += 1;
            }
            table[i] = crc;
            i += 1;
        }
        table
    };
    let mut crc = 0xffff_ffffu32;
    for &b in data {
        crc = TABLE[((crc ^ b as u32) & 0xff) as usize] ^ (crc >> 8);
    }
    crc ^ 0xffff_ffff
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::model::{BuildInfo, PanicInfo};

    fn sample_report() -> CrashReport {
        let mut build = BuildInfo::new("zoo-sim", "0.2.0");
        build.build_id = "abc123".into();
        build.channel = "beta".into();
        build.engine_version = "0.1.0-dev".into();
        let mut report = CrashReport::new(
            build,
            PanicInfo {
                message: "index out of bounds\nsecond line\ttabbed \\ backslash".into(),
                file: Some("src/main.rs".into()),
                line: Some(42),
                column: Some(7),
                thread_name: Some("main".into()),
            },
        );
        report.report_id = "1700000000000-1234-0".into();
        report.timestamp_unix_ms = 1_700_000_000_000;
        report.breadcrumbs = vec![
            Breadcrumb::at(1000, "scene", "loaded savanna"),
            Breadcrumb::at(2000, "ui", "clicked\nplay").with_level("warning"),
        ];
        report.threads = vec![
            ThreadInfo {
                name: "main".into(),
                id: "ThreadId(1)".into(),
                crashed: true,
                frames: vec!["zoo::update".into(), "zoo::main".into()],
            },
            ThreadInfo {
                name: "audio".into(),
                id: "ThreadId(2)".into(),
                crashed: false,
                frames: Vec::new(),
            },
        ];
        report.modules = vec![ModuleInfo {
            name: "libzoo.so".into(),
            version: "0.2.0".into(),
            path: "/opt/zoo/libzoo.so".into(),
        }];
        report.tags.insert("scene".into(), "savanna".into());
        report
    }

    #[test]
    fn crc32_known_vector() {
        // Standard CRC-32 check value for "123456789".
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn minidump_round_trip_full() {
        let report = sample_report();
        let dump = Minidump::from_report(&report, Some("frame0\nframe1".into()));
        let bytes = dump.to_bytes();
        assert_eq!(&bytes[..8], MAGIC);
        let parsed = Minidump::parse(&bytes).unwrap();
        assert_eq!(parsed, dump);
        assert_eq!(parsed.panic_line, Some(42));
        assert_eq!(parsed.breadcrumbs.len(), 2);
        assert_eq!(parsed.breadcrumbs[1].message, "clicked\nplay");
        assert_eq!(parsed.threads[0].frames.len(), 2);
        assert_eq!(parsed.tags, vec![("scene".to_string(), "savanna".to_string())]);
    }

    #[test]
    fn minidump_round_trip_minimal() {
        let dump = Minidump {
            version: VERSION,
            timestamp_unix_ms: 5,
            report_id: "r1".into(),
            ..Minidump::default()
        };
        let parsed = Minidump::parse(&dump.to_bytes()).unwrap();
        assert_eq!(parsed, dump);
        assert_eq!(parsed.panic_file, None);
    }

    #[test]
    fn minidump_rejects_bad_magic_crc_truncation() {
        let dump = Minidump::from_report(&sample_report(), None);
        let bytes = dump.to_bytes();

        let mut bad_magic = bytes.clone();
        bad_magic[0] = b'X';
        assert_eq!(Minidump::parse(&bad_magic), Err(MinidumpError::BadMagic));

        // Flip a payload byte: structure intact, CRC catches it.
        let mut corrupt = bytes.clone();
        let mid = corrupt.len() / 2;
        corrupt[mid] ^= 0xff;
        assert_eq!(Minidump::parse(&corrupt), Err(MinidumpError::BadCrc));

        assert_eq!(
            Minidump::parse(&bytes[..bytes.len() - 10]),
            Err(MinidumpError::Truncated)
        );
        assert_eq!(Minidump::parse(b"tiny"), Err(MinidumpError::Truncated));
    }

    #[test]
    fn minidump_skips_unknown_sections() {
        // Hand-build a container with one known + one unknown
        // section, as a newer writer might produce.
        let mut out = Vec::new();
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&99u64.to_le_bytes());
        out.extend_from_slice(&2u32.to_le_bytes());
        let meta = "report_id=future-1\napp_name=zoo-sim";
        out.extend_from_slice(&section::META.to_le_bytes());
        out.extend_from_slice(&(meta.len() as u32).to_le_bytes());
        out.extend_from_slice(meta.as_bytes());
        let future = "some future payload";
        out.extend_from_slice(&999u32.to_le_bytes());
        out.extend_from_slice(&(future.len() as u32).to_le_bytes());
        out.extend_from_slice(future.as_bytes());
        let crc = crc32(&out);
        out.extend_from_slice(&crc.to_le_bytes());

        let parsed = Minidump::parse(&out).unwrap();
        assert_eq!(parsed.report_id, "future-1");
        assert_eq!(parsed.timestamp_unix_ms, 99);
    }

    #[test]
    fn minidump_writes_into_queue_dir() {
        let dir = std::env::temp_dir()
            .join(format!("tork_minidump_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let queue = ReportQueue::open(&dir).unwrap();
        let dump = Minidump::from_report(&sample_report(), Some(capture_backtrace_text()));
        let path = dump.write_to_queue(&queue).unwrap();
        assert_eq!(path.file_name().unwrap().to_string_lossy(), "1700000000000-1234-0.dmp");
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(Minidump::parse(&bytes).unwrap(), dump);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
