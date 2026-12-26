//! Typed validation errors for the frame graph.
//!
//! Every way a graph can be malformed is a distinct variant so the
//! editor / harness can point at the exact pass and resource instead
//! of printing a generic "invalid graph".

use std::fmt;

/// Errors returned while building or compiling a [`crate::FrameGraph`].
#[derive(Debug, Clone, PartialEq)]
pub enum GraphError {
    /// Two resources were declared with the same name.
    DuplicateResource { name: String },
    /// Two passes were added with the same name.
    DuplicatePass { name: String },
    /// A pass uses a resource id that was never declared.
    UndeclaredResource { pass: String, resource: u32 },
    /// A pass declares an explicit dependency on an unknown pass.
    UnknownDependency { pass: String, dependency: String },
    /// A pass lists the same resource twice (e.g. once as read and
    /// once as write). Use a single `ReadWrite` use instead.
    ConflictingUse { pass: String, resource: String },
    /// A workgroup dimension is zero.
    InvalidWorkgroup { pass: String, workgroup: [u32; 3] },
    /// A dispatch extent dimension is zero (nothing to dispatch).
    EmptyDispatch { pass: String, extent: [u32; 3] },
    /// Explicit dependencies form a cycle; `passes` are the passes
    /// that could not be scheduled, in insertion order.
    Cycle { passes: Vec<String> },
    /// A transient (non-imported) resource is read before any pass
    /// writes it. Imported resources are exempt: their contents come
    /// from outside the graph (scene buffers, persistent state).
    UninitializedRead { pass: String, resource: String },
    /// Two dependent accesses to one resource need a barrier between
    /// them, but automatic barrier insertion was disabled in
    /// [`crate::CompileOptions`]. This is the write-after-write /
    /// read-after-write / write-after-read hazard check.
    HazardWithoutBarrier {
        resource: String,
        first_pass: String,
        second_pass: String,
        hazard: crate::HazardKind,
    },
}

impl fmt::Display for GraphError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GraphError::DuplicateResource { name } => {
                write!(f, "duplicate resource name '{name}'")
            }
            GraphError::DuplicatePass { name } => write!(f, "duplicate pass name '{name}'"),
            GraphError::UndeclaredResource { pass, resource } => {
                write!(f, "pass '{pass}' uses undeclared resource id {resource}")
            }
            GraphError::UnknownDependency { pass, dependency } => {
                write!(f, "pass '{pass}' depends on unknown pass '{dependency}'")
            }
            GraphError::ConflictingUse { pass, resource } => write!(
                f,
                "pass '{pass}' lists resource '{resource}' more than once; \
                 use a single ReadWrite use"
            ),
            GraphError::InvalidWorkgroup { pass, workgroup } => {
                write!(f, "pass '{pass}' has invalid workgroup {workgroup:?}")
            }
            GraphError::EmptyDispatch { pass, extent } => {
                write!(f, "pass '{pass}' has empty dispatch extent {extent:?}")
            }
            GraphError::Cycle { passes } => {
                write!(f, "dependency cycle involving passes {passes:?}")
            }
            GraphError::UninitializedRead { pass, resource } => write!(
                f,
                "pass '{pass}' reads transient resource '{resource}' before any pass writes it"
            ),
            GraphError::HazardWithoutBarrier {
                resource,
                first_pass,
                second_pass,
                hazard,
            } => write!(
                f,
                "{hazard:?} hazard on '{resource}' between '{first_pass}' and \
                 '{second_pass}' with automatic barriers disabled"
            ),
        }
    }
}

impl std::error::Error for GraphError {}

/// Convenience result alias.
pub type Result<T> = std::result::Result<T, GraphError>;
