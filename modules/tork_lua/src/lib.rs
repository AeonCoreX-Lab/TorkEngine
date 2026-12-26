//! tork_lua — optional Lua scripting module for TorkEngine.
//!
//! Lua support is an **opt-in, compile-time tier**: the `lua` Cargo
//! feature is off by default and nothing is linked unless a project
//! enables it. With the feature off this crate is a zero-dependency
//! host layer (script manifest, host-function whitelist registry,
//! sandbox limits/policy, typed boundary values) and execution entry
//! points return [`Error::FeatureDisabled`]. With the feature on, a
//! real Lua 5.4 interpreter (vendored sources, via the `mlua` crate)
//! runs scripts in a sandbox: no `os`/`io`/`package`/`debug`
//! globals, no dynamic code loading, instruction and memory limits,
//! and host access only through explicitly whitelisted functions.
//!
//! Upstream: Lua by Lua.org / PUC-Rio, MIT licence; `mlua` bindings,
//! MIT licence. See README.md for the licence citations.

pub mod binding;
pub mod error;
pub mod host;
pub mod limits;
pub mod manifest;
#[cfg(feature = "lua")]
pub mod runtime;
pub mod sandbox;
pub mod value;

pub use binding::{BindingRegistry, HostBinding};
pub use error::{Error, Result};
pub use host::ScriptHost;
pub use limits::SandboxLimits;
pub use manifest::ScriptManifest;
#[cfg(feature = "lua")]
pub use runtime::LuaRuntime;
pub use value::ScriptValue;
