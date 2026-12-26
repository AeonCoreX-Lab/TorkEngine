//! Crash report data model and its JSON serialisation.

use super::breadcrumbs::{now_unix_ms, Breadcrumb};
use super::json;
use super::redact::Redactor;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};

/// Current report schema version. Bump on breaking field changes.
pub const SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BuildInfo {
    pub app_name: String,
    pub app_version: String,
    /// Build/commit identifier, e.g. a git short hash.
    pub build_id: String,
    /// Release channel: "stable", "beta", "dev", ...
    pub channel: String,
    pub engine_version: String,
    pub os: String,
    pub arch: String,
}

impl BuildInfo {
    pub fn new(app_name: impl Into<String>, app_version: impl Into<String>) -> Self {
        Self {
            app_name: app_name.into(),
            app_version: app_version.into(),
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            ..Self::default()
        }
    }
    fn to_json(&self) -> String {
        let mut o = json::Object::new();
        o.str("app_name", &self.app_name)
            .str("app_version", &self.app_version)
            .str("build_id", &self.build_id)
            .str("channel", &self.channel)
            .str("engine_version", &self.engine_version)
            .str("os", &self.os)
            .str("arch", &self.arch);
        o.finish()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PanicInfo {
    pub message: String,
    /// Source file, if the panic carried a location.
    pub file: Option<String>,
    pub line: Option<u32>,
    pub column: Option<u32>,
    pub thread_name: Option<String>,
}

impl PanicInfo {
    fn to_json(&self) -> String {
        let mut o = json::Object::new();
        o.str("message", &self.message)
            .opt_str("file", self.file.as_deref())
            .opt_str("thread_name", self.thread_name.as_deref());
        match self.line {
            Some(l) => {
                o.u64("line", l as u64);
            }
            None => {
                o.raw("line", "null");
            }
        }
        match self.column {
            Some(c) => {
                o.u64("column", c as u64);
            }
            None => {
                o.raw("column", "null");
            }
        }
        o.finish()
    }
}

/// One thread in the report. Frame strings are whatever the caller
/// captured (symbol names); this crate does no unwinding or
/// symbolication of its own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThreadInfo {
    pub name: String,
    /// Caller/platform thread id as text (ids differ per OS).
    pub id: String,
    pub crashed: bool,
    pub frames: Vec<String>,
}

impl ThreadInfo {
    pub fn current(crashed: bool) -> Self {
        let t = std::thread::current();
        Self {
            name: t.name().unwrap_or("<unnamed>").to_string(),
            id: format!("{:?}", t.id()),
            crashed,
            frames: Vec::new(),
        }
    }
    fn to_json(&self) -> String {
        let mut o = json::Object::new();
        o.str("name", &self.name)
            .str("id", &self.id)
            .bool("crashed", self.crashed)
            .raw("frames", &json::string_array(&self.frames));
        o.finish()
    }
}

/// One loaded module / shared library, as known to the caller.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModuleInfo {
    pub name: String,
    pub version: String,
    pub path: String,
}

impl ModuleInfo {
    fn to_json(&self) -> String {
        let mut o = json::Object::new();
        o.str("name", &self.name).str("version", &self.version).str("path", &self.path);
        o.finish()
    }
}

/// Best-effort loaded-module list. On Linux this parses
/// `/proc/self/maps` for unique file-backed paths; on other
/// platforms it returns an empty list and the caller supplies
/// modules itself. Paths are raw — run the report through a
/// [`Redactor`] before upload.
pub fn loaded_modules() -> Vec<ModuleInfo> {
    #[cfg(target_os = "linux")]
    {
        let Ok(maps) = std::fs::read_to_string("/proc/self/maps") else {
            return Vec::new();
        };
        let mut seen: Vec<String> = Vec::new();
        for line in maps.lines() {
            if let Some(idx) = line.find('/') {
                let path = line[idx..].trim().to_string();
                if !path.is_empty() && !seen.contains(&path) {
                    seen.push(path);
                }
            }
        }
        seen.into_iter()
            .map(|path| {
                let name = path.rsplit('/').next().unwrap_or(&path).to_string();
                ModuleInfo { name, version: String::new(), path }
            })
            .collect()
    }
    #[cfg(not(target_os = "linux"))]
    {
        Vec::new()
    }
}

static REPORT_COUNTER: AtomicU64 = AtomicU64::new(0);

fn generate_report_id() -> String {
    let n = REPORT_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{}-{}-{}", now_unix_ms(), std::process::id(), n)
}

/// A complete crash report. Serialises to JSON with this crate's
/// own writer; there is no parser (the receiving side owns that).
#[derive(Clone, Debug)]
pub struct CrashReport {
    pub report_id: String,
    pub timestamp_unix_ms: u64,
    pub build: BuildInfo,
    pub panic: PanicInfo,
    pub breadcrumbs: Vec<Breadcrumb>,
    pub threads: Vec<ThreadInfo>,
    pub modules: Vec<ModuleInfo>,
    /// Explicit user consent to upload. Defaults to `false`:
    /// no consent, no upload payload (see `upload`).
    pub user_consent: bool,
    pub session_id: Option<String>,
    pub tags: BTreeMap<String, String>,
}

impl CrashReport {
    pub fn new(build: BuildInfo, panic: PanicInfo) -> Self {
        Self {
            report_id: generate_report_id(),
            timestamp_unix_ms: now_unix_ms(),
            build,
            panic,
            breadcrumbs: Vec::new(),
            threads: vec![ThreadInfo::current(true)],
            modules: Vec::new(),
            user_consent: false,
            session_id: None,
            tags: BTreeMap::new(),
        }
    }

    /// Return a copy with usernames/home paths/emails scrubbed from
    /// every free-text field. The original is untouched, so a local
    /// copy can stay detailed while the uploaded copy is scrubbed.
    pub fn redacted(&self, redactor: &Redactor) -> CrashReport {
        let mut r = self.clone();
        r.panic.message = redactor.scrub(&r.panic.message);
        r.panic.file = r.panic.file.as_deref().map(|f| redactor.scrub(f));
        for c in &mut r.breadcrumbs {
            c.message = redactor.scrub(&c.message);
            c.category = redactor.scrub(&c.category);
        }
        for t in &mut r.threads {
            t.name = redactor.scrub(&t.name);
            for f in &mut t.frames {
                *f = redactor.scrub(f);
            }
        }
        for m in &mut r.modules {
            m.path = redactor.scrub(&m.path);
            m.name = redactor.scrub(&m.name);
        }
        for v in r.tags.values_mut() {
            *v = redactor.scrub(v);
        }
        r
    }

    pub fn to_json(&self) -> String {
        let crumbs: Vec<String> = self
            .breadcrumbs
            .iter()
            .map(|c| {
                let mut o = json::Object::new();
                o.u64("timestamp_unix_ms", c.timestamp_unix_ms)
                    .str("category", &c.category)
                    .str("level", &c.level)
                    .str("message", &c.message);
                o.finish()
            })
            .collect();
        let threads: Vec<String> = self.threads.iter().map(|t| t.to_json()).collect();
        let modules: Vec<String> = self.modules.iter().map(|m| m.to_json()).collect();
        let mut tags = json::Object::new();
        for (k, v) in &self.tags {
            tags.str(k, v);
        }
        let mut o = json::Object::new();
        o.u64("schema_version", SCHEMA_VERSION as u64)
            .str("report_id", &self.report_id)
            .u64("timestamp_unix_ms", self.timestamp_unix_ms)
            .raw("build", &self.build.to_json())
            .raw("panic", &self.panic.to_json())
            .raw("breadcrumbs", &json::array(&crumbs))
            .raw("threads", &json::array(&threads))
            .raw("modules", &json::array(&modules))
            .bool("user_consent", self.user_consent)
            .opt_str("session_id", self.session_id.as_deref())
            .raw("tags", &tags.finish());
        o.finish()
    }
}
