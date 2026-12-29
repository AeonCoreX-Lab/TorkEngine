//! [`Bridge`]: the frame-level object producers and the backend
//! share. One `submit` hands the whole frame across in a single
//! call — that is the entire point of the module: a C/C++ backend
//! (Bullet, PhysX, Steam Audio, SoLoud, libpd, ...) pays one FFI
//! crossing per system batch instead of one per entity.

use crate::buffer::{BufferCapacities, CommandBuffer};
use crate::command::CommandView;
use crate::handle::{Handle, HandleAllocator};
use crate::ring::RingBuffer;

/// Summary of one submitted frame, kept in a bounded ring so tools
/// and tests can inspect recent frame shapes without allocating.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct FrameSummary {
    pub frame: u64,
    pub commands: u32,
    pub transforms: u32,
    pub spawns: u32,
    pub despawns: u32,
    pub audio_events: u32,
    /// Buffer-upload records submitted this frame (appended field).
    pub uploads: u32,
    /// Buffer-upload payload bytes submitted this frame.
    pub upload_bytes: u32,
}

/// Borrowed view of one submitted frame: every arena, ready to walk.
/// Valid only for the duration of the submit callback.
#[derive(Clone, Copy, Debug)]
pub struct BatchView<'a> {
    buffer: &'a CommandBuffer,
    pub frame: u64,
}

impl<'a> BatchView<'a> {
    pub fn command_count(&self) -> usize {
        self.buffer.command_count()
    }
    pub fn transform_count(&self) -> usize {
        self.buffer.transform_count()
    }
    pub fn spawn_count(&self) -> usize {
        self.buffer.spawn_count()
    }
    pub fn despawn_count(&self) -> usize {
        self.buffer.despawn_count()
    }
    pub fn audio_event_count(&self) -> usize {
        self.buffer.audio_event_count()
    }
    pub fn upload_count(&self) -> usize {
        self.buffer.upload_count()
    }
    pub fn upload_byte_count(&self) -> usize {
        self.buffer.upload_byte_count()
    }
    /// Decoded batches in queue order.
    pub fn commands(&self) -> impl Iterator<Item = CommandView<'a>> + 'a {
        self.buffer.commands()
    }
    /// Raw arenas, for consumers that walk headers themselves
    /// (exactly what the C ABI exposes).
    pub fn buffer(&self) -> &'a CommandBuffer {
        self.buffer
    }
}

/// How many submitted-frame summaries the bridge retains.
pub const FRAME_HISTORY: usize = 128;

#[derive(Debug)]
pub struct Bridge {
    buffer: CommandBuffer,
    handles: HandleAllocator,
    history: RingBuffer<FrameSummary>,
    frame: u64,
}

impl Bridge {
    pub fn new() -> Self {
        Self::with_capacity(BufferCapacities::DEFAULT_FRAME, 8192)
    }

    pub fn with_capacity(caps: BufferCapacities, handle_capacity: usize) -> Self {
        Self {
            buffer: CommandBuffer::with_capacity(caps),
            handles: HandleAllocator::with_capacity(handle_capacity),
            history: RingBuffer::with_capacity(FRAME_HISTORY),
            frame: 0,
        }
    }

    /// The buffer producers append batches to during the frame.
    pub fn buffer_mut(&mut self) -> &mut CommandBuffer {
        &mut self.buffer
    }

    pub fn buffer(&self) -> &CommandBuffer {
        &self.buffer
    }

    pub fn handles_mut(&mut self) -> &mut HandleAllocator {
        &mut self.handles
    }

    pub fn handles(&self) -> &HandleAllocator {
        &self.handles
    }

    /// Issue a generational handle for a new entity.
    pub fn alloc_handle(&mut self) -> Handle {
        self.handles.alloc()
    }

    /// Retire a handle (stale copies stop resolving immediately).
    pub fn free_handle(&mut self, handle: Handle) -> bool {
        self.handles.free(handle)
    }

    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Recent submitted frames, oldest first.
    pub fn history(&self) -> impl Iterator<Item = FrameSummary> + '_ {
        self.history.iter()
    }

    pub fn last_frame(&self) -> Option<FrameSummary> {
        let len = self.history.len();
        if len == 0 {
            None
        } else {
            self.history.get(len - 1)
        }
    }

    /// Hand the whole frame to `sink` in one call, then clear the
    /// buffer for reuse (allocations are kept). Returns the frame
    /// summary that was recorded in the history ring.
    ///
    /// Submitting an empty frame is legal and still advances the
    /// frame counter, so frame numbers never silently skip.
    pub fn submit(&mut self, sink: impl FnOnce(BatchView<'_>)) -> FrameSummary {
        let summary = FrameSummary {
            frame: self.frame,
            commands: self.buffer.command_count() as u32,
            transforms: self.buffer.transform_count() as u32,
            spawns: self.buffer.spawn_count() as u32,
            despawns: self.buffer.despawn_count() as u32,
            audio_events: self.buffer.audio_event_count() as u32,
            uploads: self.buffer.upload_count() as u32,
            upload_bytes: self.buffer.upload_byte_count() as u32,
        };
        sink(BatchView { buffer: &self.buffer, frame: self.frame });
        self.buffer.clear();
        self.history.push_overwrite(summary);
        self.frame += 1;
        summary
    }
}

impl Default for Bridge {
    fn default() -> Self {
        Self::new()
    }
}
