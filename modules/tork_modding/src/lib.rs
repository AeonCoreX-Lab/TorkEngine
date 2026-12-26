//! `tork_modding` — sandboxed modding layer for TorkEngine.
//!
//! Own implementation, no dependencies. A mod is a manifest
//! (name/version/permissions) plus a program for a small deterministic
//! stack bytecode VM. The sandbox is structural:
//!
//! - the instruction set has no filesystem, network, process,
//!   environment, time or randomness opcode — a mod cannot even
//!   express those operations;
//! - the only way out is a host call, and only to functions the host
//!   explicitly registered in the [`HostRegistry`] whitelist, each
//!   optionally gated by a [`Permission`] the mod must have declared;
//! - fuel, operand-stack, linear-memory and call-depth limits are
//!   enforced by the VM on every run.
//!
//! See the crate README for the text formats and honest limits.

pub mod assembler;
pub mod error;
pub mod host;
pub mod instruction;
pub mod limits;
pub mod loader;
pub mod manifest;
pub mod permission;
pub mod vm;

pub use assembler::assemble;
pub use error::{Error, Result};
pub use host::HostRegistry;
pub use instruction::{Instruction, Program};
pub use limits::Limits;
pub use loader::{load_mod, LoadedMod};
pub use manifest::{Manifest, Version};
pub use permission::Permission;
pub use vm::{Outcome, Vm};
