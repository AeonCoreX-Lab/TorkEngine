//! Indirect draw command compaction.
//!
//! After the occlusion test produces one visibility flag per
//! instance, the surviving draw commands are stream-compacted into
//! a dense buffer the GPU consumes with a single indirect draw.
//! The command layout matches Vulkan's
//! `VkDrawIndexedIndirectCommand` (and Godot RenderingDevice's
//! indirect draw expectations) field for field.

/// One indexed indirect draw command, `repr(C)` so the CPU buffer
/// can be uploaded verbatim once GPU wiring lands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct DrawIndexedIndirect {
    pub index_count: u32,
    pub instance_count: u32,
    pub first_index: u32,
    pub vertex_offset: i32,
    pub first_instance: u32,
}

impl DrawIndexedIndirect {
    pub fn new(
        index_count: u32,
        instance_count: u32,
        first_index: u32,
        vertex_offset: i32,
        first_instance: u32,
    ) -> DrawIndexedIndirect {
        DrawIndexedIndirect {
            index_count,
            instance_count,
            first_index,
            vertex_offset,
            first_instance,
        }
    }

    /// A command that draws nothing (zero indices); used to pad or
    /// neutralise slots without changing buffer size.
    pub const EMPTY: DrawIndexedIndirect = DrawIndexedIndirect {
        index_count: 0,
        instance_count: 0,
        first_index: 0,
        vertex_offset: 0,
        first_instance: 0,
    };

    pub fn is_empty(&self) -> bool {
        self.index_count == 0 || self.instance_count == 0
    }
}

/// Compact `commands` down to those whose visibility flag is set,
/// preserving order. If the slices differ in length, the shorter
/// one wins: commands without a flag are dropped (never drawn
/// untested), flags without a command are ignored.
pub fn compact_indirect(
    commands: &[DrawIndexedIndirect],
    visible: &[bool],
) -> Vec<DrawIndexedIndirect> {
    let mut out = Vec::with_capacity(commands.len().min(visible.len()));
    for (cmd, &vis) in commands.iter().zip(visible.iter()) {
        if vis {
            out.push(*cmd);
        }
    }
    out
}

/// Compaction into a caller-owned buffer (the shape the GPU version
/// takes: fixed output buffer + count). Writes at most `out.len()`
/// commands and returns how many were written. Commands beyond the
/// output capacity are dropped and not counted.
pub fn compact_into(
    commands: &[DrawIndexedIndirect],
    visible: &[bool],
    out: &mut [DrawIndexedIndirect],
) -> usize {
    let mut written = 0;
    for (cmd, &vis) in commands.iter().zip(visible.iter()) {
        if !vis {
            continue;
        }
        if written >= out.len() {
            break;
        }
        out[written] = *cmd;
        written += 1;
    }
    written
}

/// Indices of the visible instances, in order. Useful when the
/// caller needs to rebuild per-instance data (transforms, material
/// indices) alongside the compacted commands.
pub fn visible_indices(visible: &[bool]) -> Vec<u32> {
    visible
        .iter()
        .enumerate()
        .filter(|(_, &v)| v)
        .map(|(i, _)| i as u32)
        .collect()
}
