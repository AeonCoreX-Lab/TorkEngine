//! Crash reporting (own implementation, zero dependencies).
//!
//! Inspired by the shape of established crash reporters — a
//! structured report, breadcrumbs, an on-disk queue, consent-gated
//! upload — but written from scratch for TorkEngine. No code is
//! copied from any upstream project; see the README licence note.
//!
//! Honest limits: Rust panics only. The panic hook also writes
//! an own Tork minidump container (`TORKDMP1`, `minidump`) beside
//! the JSON report; that is NOT a Microsoft MDMP minidump and
//! carries no registers, memory or native stack unwinding. No
//! native minidump capture, no symbolication, no out-of-process
//! handler, and no HTTP sending (payload + retry policy only).

pub mod breadcrumbs;
pub mod hook;
pub mod json;
pub mod minidump;
pub mod model;
pub mod queue;
pub mod redact;
pub mod upload;

pub use breadcrumbs::{Breadcrumb, BreadcrumbRing};
pub use hook::{install_panic_hook, is_installed, record_breadcrumb, set_user_consent, CrashConfig};
pub use minidump::{capture_backtrace_text, Minidump, MinidumpError};
pub use model::{loaded_modules, BuildInfo, CrashReport, ModuleInfo, PanicInfo, ThreadInfo, SCHEMA_VERSION};
pub use queue::ReportQueue;
pub use redact::Redactor;
pub use upload::{build_payload, RetryPolicy, UploadConfig, UploadError, UploadPayload};
