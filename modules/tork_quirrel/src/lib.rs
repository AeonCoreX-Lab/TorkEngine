//! tork_quirrel — optional Quirrel scripting host layer.
//!
//! This is an **optional, compile-time tier** module: it is not
//! TorkEngine's default scripting path and nothing here is linked
//! unless a project opts in. Quirrel is Gaijin Entertainment's
//! dynamically typed scripting language (branched from Squirrel
//! in 2019): C-like syntax, classes, closures, generators,
//! coroutines, reference-counted memory with cycle collection,
//! modules with hot reload.
//!
//! The host layer (manifest, binding registry for functions /
//! generators / classes, hot-reload watcher, compile queue,
//! sandbox limits, GC/stack budget model, diagnostic mapping) is
//! TorkEngine's own Rust implementation with zero dependencies.
//! The native Quirrel VM is not vendored; with the
//! `quirrel-ffi` feature it is built from the pinned upstream
//! source and linked through `native/tork_quirrel_bridge.cpp`
//! (C ABI in `native/tork_quirrel.h`). Without the feature, VM
//! entry points fail explicitly with `Error::FeatureDisabled`
//! — never a silent fallback.
//!
//! Upstream: Quirrel by Gaijin Entertainment, MIT (see README.md
//! for the licence citation verified from the primary source).

pub mod binding;
pub mod budget;
pub mod diagnostic;
pub mod error;
pub mod ffi;
pub mod host;
pub mod manifest;
pub mod queue;
pub mod sandbox;
pub mod value;
pub mod watcher;

pub use binding::{BindingRegistry, HostClass};
pub use budget::{Budget, GcAdvice};
pub use diagnostic::{Diagnostic, Severity};
pub use error::{Error, Result};
pub use host::{ModuleState, ScriptHost};
pub use manifest::{Capability, ScriptManifest};
pub use queue::{CompileQueue, Priority};
pub use sandbox::SandboxLimits;
#[cfg(feature = "quirrel-ffi")]
pub use ffi::NativeVm;
pub use value::{FunctionKind, Signature, ValueType};
pub use watcher::HotReloadWatcher;
