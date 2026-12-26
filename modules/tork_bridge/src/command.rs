//! Command vocabulary of the bridge.
//!
//! A frame's work is a short list of *batch* commands — one per
//! system, not one per entity. Each [`CommandHeader`] points into the
//! command buffer's arenas by `(offset, count)`, so the header list
//! stays small and the payloads stay contiguous:
//!
//! | Kind | Arena payload |
//! |---|---|
//! | `TransformBatch` | handles + packed `f32` transforms |
//! | `SpawnBatch` | handles + archetype ids + packed initial transforms |
//! | `DespawnBatch` | handles |
//! | `AudioEventBatch` | [`AudioEvent`] records |
//!
//! Offsets are element offsets into the arena for that kind, counted
//! in entities/events (not floats). The same header layout is exposed
//! to C as `TorkCommandHeader`.

use crate::handle::Handle;
use crate::transform::Transform;
use std::fmt;

/// Discriminant of a batch command. Values are part of the C ABI and
/// must never be renumbered; append new kinds at the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum CommandKind {
    TransformBatch = 0,
    SpawnBatch = 1,
    DespawnBatch = 2,
    AudioEventBatch = 3,
}

impl CommandKind {
    pub fn from_u32(value: u32) -> Option<CommandKind> {
        match value {
            0 => Some(CommandKind::TransformBatch),
            1 => Some(CommandKind::SpawnBatch),
            2 => Some(CommandKind::DespawnBatch),
            3 => Some(CommandKind::AudioEventBatch),
            _ => None,
        }
    }
}

/// One batch command: `count` elements starting at `offset` in the
/// arena for `kind`. `#[repr(C)]`, 12 bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct CommandHeader {
    pub kind: CommandKind,
    pub offset: u32,
    pub count: u32,
}

/// One audio event in an `AudioEventBatch`. `#[repr(C)]` so a C/C++
/// audio backend (Steam Audio, SoLoud, libpd, ...) reads the array
/// directly. `source` is the emitting entity, or
/// [`Handle::INVALID`] for non-spatial/UI sounds.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct AudioEvent {
    pub source: Handle,
    pub clip_id: u32,
    /// Caller-defined flag bits (loop, spatial, priority, ...); the
    /// bridge transports them without interpreting them.
    pub flags: u32,
    pub volume: f32,
    pub pitch: f32,
    pub position: [f32; 3],
}

impl AudioEvent {
    pub fn new(source: Handle, clip_id: u32) -> Self {
        Self {
            source,
            clip_id,
            flags: 0,
            volume: 1.0,
            pitch: 1.0,
            position: [0.0; 3],
        }
    }
}

/// A borrowed, decoded view of one batch command. Slices point into
/// the command buffer's arenas and are valid until the buffer is
/// cleared or mutated.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CommandView<'a> {
    TransformBatch {
        handles: &'a [Handle],
        /// Packed transforms, `handles.len() * Transform::FLOATS`
        /// floats, stride [`Transform::FLOATS`].
        floats: &'a [f32],
    },
    SpawnBatch {
        handles: &'a [Handle],
        archetypes: &'a [u32],
        /// Packed initial transforms, same layout as above.
        floats: &'a [f32],
    },
    DespawnBatch {
        handles: &'a [Handle],
    },
    AudioEventBatch {
        events: &'a [AudioEvent],
    },
}

impl<'a> CommandView<'a> {
    pub fn kind(&self) -> CommandKind {
        match self {
            CommandView::TransformBatch { .. } => CommandKind::TransformBatch,
            CommandView::SpawnBatch { .. } => CommandKind::SpawnBatch,
            CommandView::DespawnBatch { .. } => CommandKind::DespawnBatch,
            CommandView::AudioEventBatch { .. } => CommandKind::AudioEventBatch,
        }
    }

    /// Number of entities/events in this batch.
    pub fn count(&self) -> usize {
        match self {
            CommandView::TransformBatch { handles, .. } => handles.len(),
            CommandView::SpawnBatch { handles, .. } => handles.len(),
            CommandView::DespawnBatch { handles } => handles.len(),
            CommandView::AudioEventBatch { events } => events.len(),
        }
    }

    /// Decode the `i`-th packed transform of a transform/spawn batch.
    pub fn transform_at(&self, i: usize) -> Option<Transform> {
        let floats = match self {
            CommandView::TransformBatch { floats, .. } => floats,
            CommandView::SpawnBatch { floats, .. } => floats,
            _ => return None,
        };
        let start = i.checked_mul(Transform::FLOATS)?;
        floats
            .get(start..start + Transform::FLOATS)
            .map(Transform::unpack)
    }
}

/// Why a batch could not be queued.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BridgeError {
    /// Parallel slices disagreed in length (e.g. 10 handles, 9
    /// transforms). Nothing was queued.
    LengthMismatch { expected: usize, actual: usize },
    /// A `try_push_*` batch would exceed the preallocated capacity.
    /// Nothing was queued; either submit/clear first or grow the
    /// buffer explicitly with `reserve`. This error is what makes
    /// the zero-per-frame-allocation guarantee enforceable instead
    /// of aspirational.
    CapacityExceeded { needed: usize, capacity: usize },
}

impl fmt::Display for BridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BridgeError::LengthMismatch { expected, actual } => {
                write!(f, "batch length mismatch: expected {expected}, got {actual}")
            }
            BridgeError::CapacityExceeded { needed, capacity } => {
                write!(f, "batch needs {needed} slots, preallocated capacity is {capacity}")
            }
        }
    }
}

impl std::error::Error for BridgeError {}
