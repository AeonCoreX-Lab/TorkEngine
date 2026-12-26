//! tork_daslang — daslang (daScript) scripting host layer.
//!
//! daslang is **default-enabled** in the module registry (user
//! decision 2026-12-26) with GDScript staying on alongside. The
//! host layer (manifest, binding registry, hot-reload watcher,
//! compile queue, sandbox limits, diagnostic mapping, AOT/JIT
//! mode selection) is TorkEngine's own Rust implementation with
//! zero dependencies. The native daslang SDK is not vendored;
//! with the `daslang-ffi` feature it is built from the pinned
//! upstream source and linked through
//! `native/tork_daslang_bridge.cpp` (C ABI in
//! `native/tork_daslang.h`). Without the feature, SDK entry
//! points fail explicitly with `Error::FeatureDisabled` — never
//! a silent fallback.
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
#[cfg(feature = "daslang-ffi")]
pub use ffi::NativeHost;
