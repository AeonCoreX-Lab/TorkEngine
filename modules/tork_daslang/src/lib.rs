//! tork_daslang — optional daslang (daScript) scripting host layer.
//!
//! This is an **optional, compile-time tier** module: it is not
//! TorkEngine's default scripting path and nothing here is linked
//! unless a project opts in. The host layer (manifest, binding
//! registry, hot-reload watcher, compile queue, sandbox limits,
//! diagnostic mapping, AOT/JIT mode selection) is TorkEngine's own
//! Rust implementation with zero dependencies. The native daslang
//! SDK itself is not vendored or linked yet: the C ABI is declared
//! in `native/tork_daslang.h`, and SDK entry points fail explicitly
//! (`Error::FeatureDisabled` without the `daslang-ffi` feature,
//! typed `Error::NotImplemented` with it) — never a silent fallback.
//!
//! Upstream: daslang (formerly daScript) by Gaijin Entertainment,
//! BSD-3-Clause. See README.md for the licence citation.

pub mod binding;
pub mod diagnostic;
pub mod error;
pub mod ffi;
pub mod host;
pub mod manifest;
pub mod mode;
pub mod queue;
pub mod sandbox;
pub mod types;
pub mod watcher;

pub use binding::BindingRegistry;
pub use diagnostic::{Diagnostic, Severity};
pub use error::{Error, Result};
pub use host::{ModuleState, ScriptHost};
pub use manifest::ScriptManifest;
pub use mode::{ExecutionMode, ModeConstraints};
pub use queue::{CompileQueue, Priority};
pub use sandbox::{Budget, SandboxLimits};
pub use types::{ScriptType, Signature};
pub use watcher::HotReloadWatcher;
