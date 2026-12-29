//! The batched command buffer: arenas + headers.
//!
//! Producers append whole system batches; the consumer (a C/C++
//! backend, or Rust code) receives the entire frame in one
//! [`crate::Bridge::submit`] call and walks contiguous arrays.
//!
//! Zero per-frame allocation, concretely:
//!
//! * All arenas are allocated once in [`CommandBuffer::with_capacity`]
//!   (or grown explicitly with [`CommandBuffer::reserve`]).
//! * [`CommandBuffer::clear`] resets lengths and **keeps** capacity,
//!   so frame N+1 writes into frame N's allocations.
//! * The `try_push_*` variants refuse a batch that would exceed the
//!   preallocated capacity instead of reallocating mid-frame, so a
//!   game can assert its frame budget in tests. The plain `push_*`
//!   variants grow when needed (still amortised, still reused after
//!   `clear`).

use crate::command::{
    AudioEvent, BridgeError, BufferUpload, CommandHeader, CommandKind, CommandView,
};
use crate::handle::Handle;
use crate::transform::{pack_transforms_append, Transform};

/// Preallocation sizes for a [`CommandBuffer`], in entities/events
/// per arena (transform floats are derived: `* Transform::FLOATS`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BufferCapacities {
    pub commands: usize,
    pub transforms: usize,
    pub spawns: usize,
    pub despawns: usize,
    pub audio_events: usize,
    /// Buffer-upload records per frame.
    pub uploads: usize,
    /// Buffer-upload payload bytes per frame.
    pub upload_bytes: usize,
}

impl BufferCapacities {
    /// A reasonable default frame: a handful of system batches,
    /// thousands of transforms. Size it from measured frame data,
    /// not from hope — see the bench example.
    pub const DEFAULT_FRAME: BufferCapacities = BufferCapacities {
        commands: 64,
        transforms: 8192,
        spawns: 1024,
        despawns: 1024,
        audio_events: 512,
        uploads: 1024,
        upload_bytes: 1 << 20,
    };
}

impl Default for BufferCapacities {
    fn default() -> Self {
        BufferCapacities::DEFAULT_FRAME
    }
}

/// Live capacities of every arena, for asserting the
/// zero-allocation property (capacities must not change across
/// frames once the working set is reached).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArenaCapacities {
    pub headers: usize,
    pub transform_handles: usize,
    pub transform_floats: usize,
    pub spawn_handles: usize,
    pub spawn_archetypes: usize,
    pub spawn_floats: usize,
    pub despawn_handles: usize,
    pub audio_events: usize,
    pub uploads: usize,
    pub upload_bytes: usize,
}

#[derive(Debug)]
pub struct CommandBuffer {
    headers: Vec<CommandHeader>,
    transform_handles: Vec<Handle>,
    transform_floats: Vec<f32>,
    spawn_handles: Vec<Handle>,
    spawn_archetypes: Vec<u32>,
    spawn_floats: Vec<f32>,
    despawn_handles: Vec<Handle>,
    audio_events: Vec<AudioEvent>,
    uploads: Vec<BufferUpload>,
    upload_bytes: Vec<u8>,
}

impl CommandBuffer {
    pub fn new() -> Self {
        Self::with_capacity(BufferCapacities::DEFAULT_FRAME)
    }

    pub fn with_capacity(caps: BufferCapacities) -> Self {
        Self {
            headers: Vec::with_capacity(caps.commands),
            transform_handles: Vec::with_capacity(caps.transforms),
            transform_floats: Vec::with_capacity(caps.transforms * Transform::FLOATS),
            spawn_handles: Vec::with_capacity(caps.spawns),
            spawn_archetypes: Vec::with_capacity(caps.spawns),
            spawn_floats: Vec::with_capacity(caps.spawns * Transform::FLOATS),
            despawn_handles: Vec::with_capacity(caps.despawns),
            audio_events: Vec::with_capacity(caps.audio_events),
            uploads: Vec::with_capacity(caps.uploads),
            upload_bytes: Vec::with_capacity(caps.upload_bytes),
        }
    }

    /// Grow arenas to at least `caps` (never shrinks). Call during
    /// loading, not mid-frame, to keep the frame allocation-free.
    pub fn reserve(&mut self, caps: BufferCapacities) {
        fn grow<T>(v: &mut Vec<T>, want: usize) {
            if v.capacity() < want {
                v.reserve(want - v.len());
            }
        }
        grow(&mut self.headers, caps.commands);
        grow(&mut self.transform_handles, caps.transforms);
        grow(&mut self.transform_floats, caps.transforms * Transform::FLOATS);
        grow(&mut self.spawn_handles, caps.spawns);
        grow(&mut self.spawn_archetypes, caps.spawns);
        grow(&mut self.spawn_floats, caps.spawns * Transform::FLOATS);
        grow(&mut self.despawn_handles, caps.despawns);
        grow(&mut self.audio_events, caps.audio_events);
        grow(&mut self.uploads, caps.uploads);
        grow(&mut self.upload_bytes, caps.upload_bytes);
    }

    /// Drop all queued batches, keeping every allocation for reuse.
    pub fn clear(&mut self) {
        self.headers.clear();
        self.transform_handles.clear();
        self.transform_floats.clear();
        self.spawn_handles.clear();
        self.spawn_archetypes.clear();
        self.spawn_floats.clear();
        self.despawn_handles.clear();
        self.audio_events.clear();
        self.uploads.clear();
        self.upload_bytes.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.headers.is_empty()
    }

    pub fn command_count(&self) -> usize {
        self.headers.len()
    }

    pub fn transform_count(&self) -> usize {
        self.transform_handles.len()
    }

    pub fn spawn_count(&self) -> usize {
        self.spawn_handles.len()
    }

    pub fn despawn_count(&self) -> usize {
        self.despawn_handles.len()
    }

    pub fn audio_event_count(&self) -> usize {
        self.audio_events.len()
    }

    pub fn upload_count(&self) -> usize {
        self.uploads.len()
    }

    pub fn upload_byte_count(&self) -> usize {
        self.upload_bytes.len()
    }

    pub fn headers(&self) -> &[CommandHeader] {
        &self.headers
    }

    pub fn capacities(&self) -> ArenaCapacities {
        ArenaCapacities {
            headers: self.headers.capacity(),
            transform_handles: self.transform_handles.capacity(),
            transform_floats: self.transform_floats.capacity(),
            spawn_handles: self.spawn_handles.capacity(),
            spawn_archetypes: self.spawn_archetypes.capacity(),
            spawn_floats: self.spawn_floats.capacity(),
            despawn_handles: self.despawn_handles.capacity(),
            audio_events: self.audio_events.capacity(),
            uploads: self.uploads.capacity(),
            upload_bytes: self.upload_bytes.capacity(),
        }
    }

    // -- arena accessors (the raw contiguous arrays a backend reads) --

    pub fn transform_handles(&self) -> &[Handle] {
        &self.transform_handles
    }
    pub fn transform_floats(&self) -> &[f32] {
        &self.transform_floats
    }
    pub fn spawn_handles(&self) -> &[Handle] {
        &self.spawn_handles
    }
    pub fn spawn_archetypes(&self) -> &[u32] {
        &self.spawn_archetypes
    }
    pub fn spawn_floats(&self) -> &[f32] {
        &self.spawn_floats
    }
    pub fn despawn_handles(&self) -> &[Handle] {
        &self.despawn_handles
    }
    pub fn audio_events(&self) -> &[AudioEvent] {
        &self.audio_events
    }
    pub fn uploads(&self) -> &[BufferUpload] {
        &self.uploads
    }
    pub fn upload_bytes(&self) -> &[u8] {
        &self.upload_bytes
    }

    // -- producers ---------------------------------------------------

    fn check_lengths(expected: usize, actual: usize) -> Result<(), BridgeError> {
        if expected == actual {
            Ok(())
        } else {
            Err(BridgeError::LengthMismatch { expected, actual })
        }
    }

    fn check_capacity<T>(arena: &Vec<T>, adding: usize) -> Result<(), BridgeError> {
        let needed = arena.len() + adding;
        if needed > arena.capacity() {
            Err(BridgeError::CapacityExceeded { needed, capacity: arena.capacity() })
        } else {
            Ok(())
        }
    }

    /// Queue one transform batch: `handles[i]` moves to
    /// `transforms[i]`. Grows arenas if needed.
    pub fn push_transform_batch(
        &mut self,
        handles: &[Handle],
        transforms: &[Transform],
    ) -> Result<(), BridgeError> {
        Self::check_lengths(handles.len(), transforms.len())?;
        let offset = self.transform_handles.len() as u32;
        self.transform_handles.extend_from_slice(handles);
        pack_transforms_append(transforms, &mut self.transform_floats);
        self.headers.push(CommandHeader {
            kind: CommandKind::TransformBatch,
            offset,
            count: handles.len() as u32,
        });
        Ok(())
    }

    /// Like [`CommandBuffer::push_transform_batch`], but fails with
    /// [`BridgeError::CapacityExceeded`] instead of allocating when
    /// the batch would exceed preallocated capacity.
    pub fn try_push_transform_batch(
        &mut self,
        handles: &[Handle],
        transforms: &[Transform],
    ) -> Result<(), BridgeError> {
        Self::check_lengths(handles.len(), transforms.len())?;
        Self::check_capacity(&self.headers, 1)?;
        Self::check_capacity(&self.transform_handles, handles.len())?;
        Self::check_capacity(&self.transform_floats, transforms.len() * Transform::FLOATS)?;
        self.push_transform_batch(handles, transforms)
    }

    /// Queue one spawn batch: new `handles` of `archetypes[i]`
    /// appearing at `initial[i]`.
    pub fn push_spawn_batch(
        &mut self,
        handles: &[Handle],
        archetypes: &[u32],
        initial: &[Transform],
    ) -> Result<(), BridgeError> {
        Self::check_lengths(handles.len(), archetypes.len())?;
        Self::check_lengths(handles.len(), initial.len())?;
        let offset = self.spawn_handles.len() as u32;
        self.spawn_handles.extend_from_slice(handles);
        self.spawn_archetypes.extend_from_slice(archetypes);
        pack_transforms_append(initial, &mut self.spawn_floats);
        self.headers.push(CommandHeader {
            kind: CommandKind::SpawnBatch,
            offset,
            count: handles.len() as u32,
        });
        Ok(())
    }

    pub fn try_push_spawn_batch(
        &mut self,
        handles: &[Handle],
        archetypes: &[u32],
        initial: &[Transform],
    ) -> Result<(), BridgeError> {
        Self::check_lengths(handles.len(), archetypes.len())?;
        Self::check_lengths(handles.len(), initial.len())?;
        Self::check_capacity(&self.headers, 1)?;
        Self::check_capacity(&self.spawn_handles, handles.len())?;
        Self::check_capacity(&self.spawn_archetypes, archetypes.len())?;
        Self::check_capacity(&self.spawn_floats, initial.len() * Transform::FLOATS)?;
        self.push_spawn_batch(handles, archetypes, initial)
    }

    /// Queue one despawn batch.
    pub fn push_despawn_batch(&mut self, handles: &[Handle]) {
        let offset = self.despawn_handles.len() as u32;
        self.despawn_handles.extend_from_slice(handles);
        self.headers.push(CommandHeader {
            kind: CommandKind::DespawnBatch,
            offset,
            count: handles.len() as u32,
        });
    }

    pub fn try_push_despawn_batch(&mut self, handles: &[Handle]) -> Result<(), BridgeError> {
        Self::check_capacity(&self.headers, 1)?;
        Self::check_capacity(&self.despawn_handles, handles.len())?;
        self.push_despawn_batch(handles);
        Ok(())
    }

    /// Queue one audio event batch.
    pub fn push_audio_batch(&mut self, events: &[AudioEvent]) {
        let offset = self.audio_events.len() as u32;
        self.audio_events.extend_from_slice(events);
        self.headers.push(CommandHeader {
            kind: CommandKind::AudioEventBatch,
            offset,
            count: events.len() as u32,
        });
    }

    pub fn try_push_audio_batch(&mut self, events: &[AudioEvent]) -> Result<(), BridgeError> {
        Self::check_capacity(&self.headers, 1)?;
        Self::check_capacity(&self.audio_events, events.len())?;
        self.push_audio_batch(events);
        Ok(())
    }

    /// Queue one buffer-upload batch: each `(dst_offset, payload)`
    /// copies `payload` into GPU buffer `buffer_id` at `dst_offset`.
    /// This is the BufferedVRAM dirty-range path: only changed byte
    /// ranges cross the bridge, never the whole buffer. Empty
    /// payloads are skipped; an all-empty batch queues no header.
    /// Grows arenas if needed.
    pub fn push_upload_batch(
        &mut self,
        buffer_id: u32,
        copies: &[(u32, &[u8])],
    ) -> Result<(), BridgeError> {
        let live = copies.iter().filter(|(_, p)| !p.is_empty()).count();
        if live == 0 {
            return Ok(());
        }
        let offset = self.uploads.len() as u32;
        for &(dst_offset, payload) in copies {
            if payload.is_empty() {
                continue;
            }
            let src_offset = self.upload_bytes.len() as u32;
            self.upload_bytes.extend_from_slice(payload);
            self.uploads.push(BufferUpload {
                buffer_id,
                dst_offset,
                src_offset,
                len: payload.len() as u32,
            });
        }
        self.headers.push(CommandHeader {
            kind: CommandKind::BufferUploadBatch,
            offset,
            count: live as u32,
        });
        Ok(())
    }

    /// Like [`CommandBuffer::push_upload_batch`], but refuses to
    /// allocate past preallocated capacity (nothing queued on error).
    pub fn try_push_upload_batch(
        &mut self,
        buffer_id: u32,
        copies: &[(u32, &[u8])],
    ) -> Result<(), BridgeError> {
        let live = copies.iter().filter(|(_, p)| !p.is_empty()).count();
        if live == 0 {
            return Ok(());
        }
        let bytes: usize = copies.iter().map(|(_, p)| p.len()).sum();
        Self::check_capacity(&self.headers, 1)?;
        Self::check_capacity(&self.uploads, live)?;
        Self::check_capacity(&self.upload_bytes, bytes)?;
        self.push_upload_batch(buffer_id, copies)
    }

    /// Queue an upload batch from raw records + a payload arena, as
    /// they arrive over the C ABI. Each record's `src_offset` indexes
    /// into `payload`; records are rebased into this buffer's arena.
    /// Every record must lie inside `payload`, else
    /// [`BridgeError::LengthMismatch`] and nothing is queued.
    /// Capacity-checked, never allocates.
    pub fn push_upload_batch_raw(
        &mut self,
        records: &[BufferUpload],
        payload: &[u8],
    ) -> Result<(), BridgeError> {
        for r in records {
            let end = (r.src_offset as usize).checked_add(r.len as usize);
            match end {
                Some(end) if end <= payload.len() => {}
                _ => {
                    return Err(BridgeError::LengthMismatch {
                        expected: payload.len(),
                        actual: end.unwrap_or(usize::MAX),
                    })
                }
            }
        }
        if records.is_empty() {
            return Ok(());
        }
        Self::check_capacity(&self.headers, 1)?;
        Self::check_capacity(&self.uploads, records.len())?;
        Self::check_capacity(&self.upload_bytes, payload.len())?;
        let offset = self.uploads.len() as u32;
        let base = self.upload_bytes.len() as u32;
        self.upload_bytes.extend_from_slice(payload);
        self.uploads.extend(records.iter().map(|r| BufferUpload {
            src_offset: base + r.src_offset,
            ..*r
        }));
        self.headers.push(CommandHeader {
            kind: CommandKind::BufferUploadBatch,
            offset,
            count: records.len() as u32,
        });
        Ok(())
    }

    // -- raw producers (C ABI path: packed handle bits + packed
    //    floats, capacity-checked, never allocate) ------------------

    /// Queue a transform batch from packed handle bits and stride-10
    /// packed floats, exactly as they arrive over the C ABI.
    pub fn push_transform_batch_raw(
        &mut self,
        handle_bits: &[u64],
        packed_floats: &[f32],
    ) -> Result<(), BridgeError> {
        Self::check_lengths(handle_bits.len() * Transform::FLOATS, packed_floats.len())?;
        Self::check_capacity(&self.headers, 1)?;
        Self::check_capacity(&self.transform_handles, handle_bits.len())?;
        Self::check_capacity(&self.transform_floats, packed_floats.len())?;
        let offset = self.transform_handles.len() as u32;
        self.transform_handles
            .extend(handle_bits.iter().map(|&bits| Handle::from_bits(bits)));
        self.transform_floats.extend_from_slice(packed_floats);
        self.headers.push(CommandHeader {
            kind: CommandKind::TransformBatch,
            offset,
            count: handle_bits.len() as u32,
        });
        Ok(())
    }

    /// Queue a spawn batch from packed handle bits, archetype ids,
    /// and stride-10 packed initial transforms.
    pub fn push_spawn_batch_raw(
        &mut self,
        handle_bits: &[u64],
        archetypes: &[u32],
        packed_floats: &[f32],
    ) -> Result<(), BridgeError> {
        Self::check_lengths(handle_bits.len(), archetypes.len())?;
        Self::check_lengths(handle_bits.len() * Transform::FLOATS, packed_floats.len())?;
        Self::check_capacity(&self.headers, 1)?;
        Self::check_capacity(&self.spawn_handles, handle_bits.len())?;
        Self::check_capacity(&self.spawn_archetypes, archetypes.len())?;
        Self::check_capacity(&self.spawn_floats, packed_floats.len())?;
        let offset = self.spawn_handles.len() as u32;
        self.spawn_handles
            .extend(handle_bits.iter().map(|&bits| Handle::from_bits(bits)));
        self.spawn_archetypes.extend_from_slice(archetypes);
        self.spawn_floats.extend_from_slice(packed_floats);
        self.headers.push(CommandHeader {
            kind: CommandKind::SpawnBatch,
            offset,
            count: handle_bits.len() as u32,
        });
        Ok(())
    }

    /// Queue a despawn batch from packed handle bits.
    pub fn push_despawn_batch_raw(
        &mut self,
        handle_bits: &[u64],
    ) -> Result<(), BridgeError> {
        Self::check_capacity(&self.headers, 1)?;
        Self::check_capacity(&self.despawn_handles, handle_bits.len())?;
        let offset = self.despawn_handles.len() as u32;
        self.despawn_handles
            .extend(handle_bits.iter().map(|&bits| Handle::from_bits(bits)));
        self.headers.push(CommandHeader {
            kind: CommandKind::DespawnBatch,
            offset,
            count: handle_bits.len() as u32,
        });
        Ok(())
    }

    /// Decode header `index` into borrowed arena slices.
    pub fn command<'a>(&'a self, index: usize) -> Option<CommandView<'a>> {
        let header = *self.headers.get(index)?;
        let (offset, count) = (header.offset as usize, header.count as usize);
        let floats = |arena: &'a [f32]| -> &'a [f32] {
            &arena[offset * Transform::FLOATS..(offset + count) * Transform::FLOATS]
        };
        Some(match header.kind {
            CommandKind::TransformBatch => CommandView::TransformBatch {
                handles: &self.transform_handles[offset..offset + count],
                floats: floats(&self.transform_floats),
            },
            CommandKind::SpawnBatch => CommandView::SpawnBatch {
                handles: &self.spawn_handles[offset..offset + count],
                archetypes: &self.spawn_archetypes[offset..offset + count],
                floats: floats(&self.spawn_floats),
            },
            CommandKind::DespawnBatch => CommandView::DespawnBatch {
                handles: &self.despawn_handles[offset..offset + count],
            },
            CommandKind::AudioEventBatch => CommandView::AudioEventBatch {
                events: &self.audio_events[offset..offset + count],
            },
            CommandKind::BufferUploadBatch => CommandView::BufferUploadBatch {
                uploads: &self.uploads[offset..offset + count],
                bytes: &self.upload_bytes,
            },
        })
    }

    /// Iterate decoded batches in queue order. Allocates nothing.
    pub fn commands(&self) -> impl Iterator<Item = CommandView<'_>> + '_ {
        (0..self.headers.len()).map(move |i| self.command(i).expect("index < len"))
    }
}

impl Default for CommandBuffer {
    fn default() -> Self {
        Self::new()
    }
}
