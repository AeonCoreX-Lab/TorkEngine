//! Opt-in panic hook: when (and only when) the game installs it,
//! a Rust panic is captured as a [`CrashReport`] and enqueued on
//! disk before the previous hook runs. Nothing is uploaded here;
//! uploading is a separate, consent-gated step on next launch.
//!
//! Limits: this catches Rust panics only. Native crashes (segfault,
//! abort, GPU driver faults, OOM kills) are not captured — that
//! needs an out-of-process handler and native minidump capture,
//! which this module does not implement. The optional dump
//! written beside the JSON report is the panic-only Tork
//! minidump container (`TORKDMP1`), not Microsoft MDMP.

use super::breadcrumbs::BreadcrumbRing;
use super::model::{loaded_modules, BuildInfo, CrashReport, PanicInfo, ThreadInfo};
use super::queue::ReportQueue;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

/// Configuration for the panic hook and the global breadcrumb ring.
#[derive(Clone, Debug)]
pub struct CrashConfig {
    pub build: BuildInfo,
    /// Directory the on-disk queue writes to.
    pub queue_dir: PathBuf,
    pub breadcrumb_capacity: usize,
    /// Consent state at install time, copied into each report.
    /// Update with [`set_user_consent`] when the user decides.
    pub user_consent: bool,
    pub session_id: Option<String>,
    /// Include the best-effort loaded-module list (Linux maps).
    pub include_modules: bool,
    /// Keep at most this many queued files (reports + dumps;
    /// prune after write).
    pub max_queued: usize,
    /// Also write a Tork minidump container (`.dmp`, `TORKDMP1` —
    /// not Microsoft MDMP) beside the JSON report. Default true.
    /// Note: adding this pub field breaks external struct-literal
    /// construction without `..`; `CrashConfig::new` is the
    /// documented construction path (pre-1.0).
    pub write_minidump: bool,
}

impl CrashConfig {
    pub fn new(build: BuildInfo, queue_dir: impl Into<PathBuf>) -> Self {
        Self {
            build,
            queue_dir: queue_dir.into(),
            breadcrumb_capacity: 100,
            user_consent: false,
            session_id: None,
            include_modules: true,
            max_queued: 20,
            write_minidump: true,
        }
    }
}

struct State {
    config: CrashConfig,
    breadcrumbs: BreadcrumbRing,
    installed: bool,
}

fn state() -> &'static Mutex<Option<State>> {
    static STATE: OnceLock<Mutex<Option<State>>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(None))
}

/// Record a breadcrumb in the global ring (no-op before install).
pub fn record_breadcrumb(category: impl Into<String>, message: impl Into<String>) {
    if let Ok(mut guard) = state().lock() {
        if let Some(s) = guard.as_mut() {
            s.breadcrumbs.record(category, message);
        }
    }
}

/// Update the consent flag copied into future reports.
pub fn set_user_consent(consent: bool) {
    if let Ok(mut guard) = state().lock() {
        if let Some(s) = guard.as_mut() {
            s.config.user_consent = consent;
        }
    }
}

pub fn is_installed() -> bool {
    state().lock().map(|g| g.as_ref().map(|s| s.installed).unwrap_or(false)).unwrap_or(false)
}

/// Build a report from panic parts. Split out from the hook so it
/// can be unit-tested without actually panicking.
pub fn build_report(
    config: &CrashConfig,
    breadcrumbs: Vec<super::breadcrumbs::Breadcrumb>,
    message: String,
    file: Option<String>,
    line: Option<u32>,
    column: Option<u32>,
) -> CrashReport {
    let mut report = CrashReport::new(
        config.build.clone(),
        PanicInfo {
            message,
            file,
            line,
            column,
            thread_name: std::thread::current().name().map(|n| n.to_string()),
        },
    );
    report.breadcrumbs = breadcrumbs;
    report.threads = vec![ThreadInfo::current(true)];
    if config.include_modules {
        report.modules = loaded_modules();
    }
    report.user_consent = config.user_consent;
    report.session_id = config.session_id.clone();
    report
}

/// Install the panic hook. Opt-in: nothing happens until this is
/// called. Returns `false` if a hook was already installed (the
/// first config wins; call once at startup). The previous hook is
/// chained, so default panic output still appears.
pub fn install_panic_hook(config: CrashConfig) -> bool {
    {
        let mut guard = match state().lock() {
            Ok(g) => g,
            Err(_) => return false,
        };
        if guard.as_ref().map(|s| s.installed).unwrap_or(false) {
            return false;
        }
        let ring = BreadcrumbRing::new(config.breadcrumb_capacity);
        *guard = Some(State { config, breadcrumbs: ring, installed: true });
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // Best effort only: never panic inside the panic hook.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let message = if let Some(s) = info.payload().downcast_ref::<&str>() {
                s.to_string()
            } else if let Some(s) = info.payload().downcast_ref::<String>() {
                s.clone()
            } else {
                "panic with non-string payload".to_string()
            };
            let (file, line, column) = match info.location() {
                Some(loc) => (Some(loc.file().to_string()), Some(loc.line()), Some(loc.column())),
                None => (None, None, None),
            };
            let snapshot = {
                let guard = state().lock();
                match guard {
                    Ok(g) => g.as_ref().map(|s| (s.config.clone(), s.breadcrumbs.snapshot())),
                    Err(_) => None,
                }
            };
            if let Some((config, crumbs)) = snapshot {
                let report = build_report(&config, crumbs, message, file, line, column);
                if let Ok(queue) = ReportQueue::open(&config.queue_dir) {
                    if queue.enqueue(&report).is_ok() {
                        if config.write_minidump {
                            // Backtrace captured in-hook, so it
                            // includes hook frames (documented).
                            let dump = super::minidump::Minidump::from_report(
                                &report,
                                Some(super::minidump::capture_backtrace_text()),
                            );
                            let _ = dump.write_to_queue(&queue);
                        }
                        if config.max_queued > 0 {
                            let _ = queue.prune(config.max_queued, 0);
                        }
                    }
                }
            }
        }));
        previous(info);
    }));
    true
}
