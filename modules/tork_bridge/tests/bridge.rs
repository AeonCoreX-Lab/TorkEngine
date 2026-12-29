use std::ffi::c_void;
use tork_bridge::ffi::*;
use tork_bridge::{
    AudioEvent, Bridge, BridgeError, BufferCapacities, CommandKind, CommandView, Handle,
    HandleAllocator, RingBuffer, Transform,
};

fn sample_transform(i: usize) -> Transform {
    Transform::new(
        [i as f32, i as f32 + 0.5, -1.0],
        [0.0, 0.0, 0.0, 1.0],
        [1.0, 2.0, 1.0],
    )
}

#[test]
fn generational_handles_reject_stale_copies() {
    let mut alloc = HandleAllocator::with_capacity(4);
    let a = alloc.alloc();
    let b = alloc.alloc();
    assert!(alloc.is_alive(a) && alloc.is_alive(b));
    assert_ne!(a.index, b.index);
    assert_eq!(Handle::from_bits(a.to_bits()), a);

    assert!(alloc.free(a));
    assert!(!alloc.is_alive(a), "freed handle must be stale");
    assert!(!alloc.free(a), "double free must be rejected");

    // Slot is reused with a bumped generation; the old copy still
    // does not resolve, the new one does.
    let c = alloc.alloc();
    assert_eq!(c.index, a.index);
    assert_eq!(c.generation, a.generation + 1);
    assert!(alloc.is_alive(c));
    assert!(!alloc.is_alive(a));
    assert!(!alloc.is_alive(Handle::INVALID));
    assert_eq!(alloc.alive_count(), 2);
}

#[test]
fn transform_packing_layout_and_roundtrip() {
    let transforms: Vec<Transform> = (0..3).map(sample_transform).collect();
    let mut floats = vec![0.0f32; 3 * Transform::FLOATS];
    let written = tork_bridge::pack_transforms(&transforms, &mut floats).unwrap();
    assert_eq!(written, 30);
    // Stride-10 layout: pos(3) quat(4) scale(3).
    assert_eq!(&floats[0..10], &[0.0, 0.5, -1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 2.0, 1.0]);
    assert_eq!(Transform::unpack(&floats[10..20]), transforms[1]);
    assert_eq!(tork_bridge::packed_count(&floats), 3);
    // Too-small destination writes nothing.
    let mut small = vec![9.0f32; 5];
    assert!(tork_bridge::pack_transforms(&transforms, &mut small).is_none());
    assert!(small.iter().all(|&f| f == 9.0));
}

#[test]
fn ring_buffer_wraps_and_evicts_oldest() {
    let mut ring = RingBuffer::with_capacity(3);
    assert!(ring.is_empty());
    assert_eq!(ring.try_push(1), Ok(()));
    assert_eq!(ring.try_push(2), Ok(()));
    assert_eq!(ring.try_push(3), Ok(()));
    assert!(ring.is_full());
    assert_eq!(ring.try_push(4), Err(4), "full ring hands the value back");
    assert_eq!(ring.pop(), Some(1));
    assert_eq!(ring.try_push(4), Ok(()));
    assert_eq!(ring.iter().collect::<Vec<_>>(), vec![2, 3, 4]);
    assert_eq!(ring.push_overwrite(5), Some(2), "oldest evicted");
    assert_eq!(ring.iter().collect::<Vec<_>>(), vec![3, 4, 5]);
    assert_eq!(ring.peek(), Some(3));
    assert_eq!(ring.get(2), Some(5));
    assert_eq!(ring.get(3), None);
    ring.clear();
    assert!(ring.is_empty() && ring.pop().is_none());

    let mut zero = RingBuffer::<u32>::with_capacity(0);
    assert_eq!(zero.try_push(1), Err(1));
    assert_eq!(zero.push_overwrite(1), Some(1));
}

#[test]
fn batched_frame_decodes_all_kinds_in_order() {
    let mut bridge = Bridge::with_capacity(BufferCapacities::DEFAULT_FRAME, 64);
    let h: Vec<Handle> = (0..4).map(|_| bridge.alloc_handle()).collect();
    let transforms: Vec<Transform> = (0..4).map(sample_transform).collect();

    let buf = bridge.buffer_mut();
    buf.push_spawn_batch(&h[0..2], &[7, 9], &transforms[0..2]).unwrap();
    buf.push_transform_batch(&h, &transforms).unwrap();
    buf.push_audio_batch(&[AudioEvent::new(h[1], 42)]);
    buf.push_despawn_batch(&h[3..4]);
    assert_eq!(buf.command_count(), 4);

    let mut seen = Vec::new();
    let summary = bridge.submit(|view| {
        assert_eq!(view.frame, 0);
        for cmd in view.commands() {
            seen.push((cmd.kind(), cmd.count()));
            match cmd {
                CommandView::SpawnBatch { archetypes, .. } => {
                    assert_eq!(archetypes, &[7, 9]);
                    assert_eq!(cmd.transform_at(1), Some(transforms[1]));
                }
                CommandView::TransformBatch { handles, floats } => {
                    assert_eq!(handles, &h[..]);
                    assert_eq!(floats.len(), 4 * Transform::FLOATS);
                    assert_eq!(cmd.transform_at(3), Some(transforms[3]));
                }
                CommandView::AudioEventBatch { events } => {
                    assert_eq!(events[0].clip_id, 42);
                    assert_eq!(events[0].source, h[1]);
                }
                CommandView::DespawnBatch { handles } => assert_eq!(handles, &h[3..4]),
                CommandView::BufferUploadBatch { .. } => panic!("no uploads queued here"),
            }
        }
    });
    assert_eq!(
        seen,
        vec![
            (CommandKind::SpawnBatch, 2),
            (CommandKind::TransformBatch, 4),
            (CommandKind::AudioEventBatch, 1),
            (CommandKind::DespawnBatch, 1),
        ]
    );
    assert_eq!(summary.transforms, 4);
    assert_eq!(bridge.buffer().command_count(), 0, "submit clears for reuse");
    assert_eq!(bridge.last_frame(), Some(summary));
}

#[test]
fn length_mismatch_and_capacity_errors_queue_nothing() {
    let caps = BufferCapacities { commands: 2, transforms: 4, spawns: 2, despawns: 2, audio_events: 2, uploads: 4, upload_bytes: 256 };
    let mut bridge = Bridge::with_capacity(caps, 16);
    let h: Vec<Handle> = (0..8).map(|_| bridge.alloc_handle()).collect();
    let t: Vec<Transform> = (0..8).map(sample_transform).collect();
    let buf = bridge.buffer_mut();

    assert_eq!(
        buf.push_transform_batch(&h[0..3], &t[0..2]),
        Err(BridgeError::LengthMismatch { expected: 3, actual: 2 })
    );
    assert_eq!(buf.command_count(), 0);

    // 8 transforms into capacity 4: try_push refuses, no allocation,
    // nothing queued. Plain push grows and succeeds.
    assert!(matches!(
        buf.try_push_transform_batch(&h, &t),
        Err(BridgeError::CapacityExceeded { .. })
    ));
    assert_eq!(buf.command_count(), 0);
    buf.push_transform_batch(&h, &t).unwrap();
    assert_eq!(buf.transform_count(), 8);
}

#[test]
fn steady_state_frames_do_not_grow_capacities() {
    let caps = BufferCapacities { commands: 8, transforms: 1024, spawns: 64, despawns: 64, audio_events: 64, uploads: 64, upload_bytes: 4096 };
    let mut bridge = Bridge::with_capacity(caps, 1024);
    let h: Vec<Handle> = (0..1024).map(|_| bridge.alloc_handle()).collect();
    let t: Vec<Transform> = (0..1024).map(sample_transform).collect();
    let before = bridge.buffer().capacities();
    let floats_ptr = bridge.buffer().transform_floats().as_ptr();

    for frame in 0..30u64 {
        bridge.buffer_mut().try_push_transform_batch(&h, &t).unwrap();
        bridge.buffer_mut().try_push_audio_batch(&[AudioEvent::new(h[0], 1)]).unwrap();
        let summary = bridge.submit(|view| assert_eq!(view.transform_count(), 1024));
        assert_eq!(summary.frame, frame);
    }
    assert_eq!(bridge.buffer().capacities(), before, "no arena grew across 30 frames");
    assert_eq!(bridge.buffer().transform_floats().as_ptr(), floats_ptr, "same allocation reused");
    assert_eq!(bridge.history().count(), 30);
}

#[test]
fn frame_history_ring_is_bounded() {
    let mut bridge = Bridge::new();
    for _ in 0..(tork_bridge::FRAME_HISTORY + 10) {
        bridge.submit(|_| {});
    }
    assert_eq!(bridge.history().count(), tork_bridge::FRAME_HISTORY);
    assert_eq!(bridge.last_frame().unwrap().frame, (tork_bridge::FRAME_HISTORY + 9) as u64);
}

// -- C ABI ------------------------------------------------------------

struct Consumed {
    calls: u32,
    commands: u32,
    transforms: u32,
    audio: u32,
    first_float: f32,
}

extern "C" fn consume(view: *const TorkBatchView, user_data: *mut c_void) {
    // SAFETY: test passes a live Consumed; view is valid in-callback.
    let consumed = unsafe { &mut *(user_data as *mut Consumed) };
    let view = unsafe { &*view };
    consumed.calls += 1;
    consumed.commands = view.command_count;
    consumed.transforms = view.transform_count;
    consumed.audio = view.audio_event_count;
    if view.transform_count > 0 {
        consumed.first_float = unsafe { *view.transform_floats };
    }
    // Header walk, the way a C backend would: offsets into arenas.
    let headers = unsafe { std::slice::from_raw_parts(view.commands, view.command_count as usize) };
    assert_eq!(headers[0].kind, CommandKind::TransformBatch);
    assert_eq!(headers[0].count, view.transform_count);
}

#[test]
fn c_abi_one_submit_hands_over_whole_frame() {
    {
        let bridge = tork_bridge_create(128, 16, 16, 16, 8);
        assert!(!bridge.is_null());

        let h0 = tork_bridge_alloc_handle(bridge);
        let h1 = tork_bridge_alloc_handle(bridge);
        assert_ne!(h0, 0);
        assert_eq!(tork_bridge_handle_is_alive(bridge, h0), 1);

        let handles = [h0, h1];
        let mut floats = [0.0f32; 20];
        sample_transform(5).pack_into(&mut floats[0..10]);
        sample_transform(6).pack_into(&mut floats[10..20]);
        assert_eq!(
            tork_bridge_push_transforms(bridge, handles.as_ptr(), floats.as_ptr(), 2),
            TORK_BRIDGE_OK
        );
        let event = AudioEvent::new(Handle::from_bits(h1), 7);
        assert_eq!(tork_bridge_push_audio(bridge, &event, 1), TORK_BRIDGE_OK);
        assert_eq!(tork_bridge_command_count(bridge), 2);

        let mut consumed = Consumed { calls: 0, commands: 0, transforms: 0, audio: 0, first_float: 0.0 };
        assert_eq!(
            tork_bridge_submit(bridge, Some(consume), &mut consumed as *mut _ as *mut c_void),
            TORK_BRIDGE_OK
        );
        assert_eq!(consumed.calls, 1, "exactly one crossing for the frame");
        assert_eq!((consumed.commands, consumed.transforms, consumed.audio), (2, 2, 1));
        assert_eq!(consumed.first_float, 5.0);
        assert_eq!(tork_bridge_command_count(bridge), 0, "cleared after submit");

        // Stale handle handling across the ABI.
        assert_eq!(tork_bridge_free_handle(bridge, h0), TORK_BRIDGE_OK);
        assert_eq!(tork_bridge_handle_is_alive(bridge, h0), 0);
        assert_eq!(tork_bridge_free_handle(bridge, h0), TORK_BRIDGE_ERR_INVALID_HANDLE);

        // Null / capacity guards report instead of crashing.
        assert_eq!(tork_bridge_submit(std::ptr::null_mut(), None, std::ptr::null_mut()), TORK_BRIDGE_ERR_NULL);
        let big_handles = vec![h1; 129];
        let big_floats = vec![0.0f32; 129 * 10];
        assert_eq!(
            tork_bridge_push_transforms(bridge, big_handles.as_ptr(), big_floats.as_ptr(), 129),
            TORK_BRIDGE_ERR_CAPACITY
        );

        tork_bridge_destroy(bridge);
        tork_bridge_destroy(std::ptr::null_mut()); // no-op, must not crash
    }
}

#[test]
fn buffer_upload_batch_decodes_ranges_and_bytes() {
    let mut bridge = Bridge::new();
    let payload_a = [1u8, 2, 3, 4];
    let payload_b = [9u8; 8];
    bridge
        .buffer_mut()
        .try_push_upload_batch(7, &[(64, &payload_a), (0, &[]), (128, &payload_b)])
        .unwrap();
    // All-empty batch queues nothing.
    bridge.buffer_mut().push_upload_batch(7, &[(0, &[])]).unwrap();
    assert_eq!(bridge.buffer().command_count(), 1);
    let summary = bridge.submit(|view| {
        assert_eq!(view.upload_count(), 2);
        assert_eq!(view.upload_byte_count(), 12);
        let cmd = view.commands().next().unwrap();
        assert_eq!(cmd.kind(), CommandKind::BufferUploadBatch);
        assert_eq!(cmd.count(), 2);
        assert_eq!(cmd.upload_byte_count(), 12);
        assert_eq!(cmd.upload_bytes_at(0), Some(&payload_a[..]));
        assert_eq!(cmd.upload_bytes_at(1), Some(&payload_b[..]));
        if let CommandView::BufferUploadBatch { uploads, .. } = cmd {
            assert_eq!(uploads[0].buffer_id, 7);
            assert_eq!(uploads[0].dst_offset, 64);
            assert_eq!(uploads[1].dst_offset, 128);
        } else {
            panic!("expected upload batch");
        }
    });
    assert_eq!((summary.uploads, summary.upload_bytes), (2, 12));
}

#[test]
fn buffer_upload_raw_validates_and_capacity_queues_nothing() {
    let caps = BufferCapacities {
        commands: 4, transforms: 0, spawns: 0, despawns: 0,
        audio_events: 0, uploads: 1, upload_bytes: 8,
    };
    let mut bridge = Bridge::with_capacity(caps, 4);
    let buf = bridge.buffer_mut();
    let bad = [tork_bridge::BufferUpload { buffer_id: 1, dst_offset: 0, src_offset: 6, len: 4 }];
    assert!(matches!(
        buf.push_upload_batch_raw(&bad, &[0u8; 8]),
        Err(BridgeError::LengthMismatch { .. })
    ));
    assert_eq!(buf.command_count(), 0);
    // Two records into capacity 1: refused, nothing queued.
    let two = [
        tork_bridge::BufferUpload { buffer_id: 1, dst_offset: 0, src_offset: 0, len: 4 },
        tork_bridge::BufferUpload { buffer_id: 1, dst_offset: 4, src_offset: 4, len: 4 },
    ];
    assert!(matches!(
        buf.push_upload_batch_raw(&two, &[0u8; 8]),
        Err(BridgeError::CapacityExceeded { .. })
    ));
    assert_eq!(buf.command_count(), 0);
    assert_eq!(buf.upload_byte_count(), 0);
}

#[test]
fn c_abi_push_uploads_roundtrip() {
    let bridge = tork_bridge_create_ex(16, 4, 4, 4, 8, 16, 1024);
    assert!(!bridge.is_null());
    let payload = [10u8, 20, 30, 40, 50, 60];
    let records = [
        tork_bridge::BufferUpload { buffer_id: 3, dst_offset: 256, src_offset: 0, len: 4 },
        tork_bridge::BufferUpload { buffer_id: 3, dst_offset: 512, src_offset: 4, len: 2 },
    ];
    assert_eq!(
        tork_bridge_push_uploads(bridge, records.as_ptr(), 2, payload.as_ptr(), 6),
        TORK_BRIDGE_OK
    );
    // Out-of-payload record is a length error, queues nothing.
    let bad = [tork_bridge::BufferUpload { buffer_id: 3, dst_offset: 0, src_offset: 5, len: 4 }];
    assert_eq!(
        tork_bridge_push_uploads(bridge, bad.as_ptr(), 1, payload.as_ptr(), 6),
        TORK_BRIDGE_ERR_LENGTH
    );
    assert_eq!(tork_bridge_command_count(bridge), 1);
    assert_eq!(tork_bridge_submit(bridge, None, std::ptr::null_mut()), TORK_BRIDGE_OK);
    let mut summary = tork_bridge::FrameSummary::default();
    assert_eq!(tork_bridge_last_frame(bridge, &mut summary), TORK_BRIDGE_OK);
    assert_eq!((summary.uploads, summary.upload_bytes), (2, 6));
    tork_bridge_destroy(bridge);
}

#[test]
fn c_abi_layout_sizes_match_header() {
    // Mirrors include/tork_bridge.h (verified with gcc):
    // TorkBatchView 144, TorkFrameSummary 40, TorkBufferUpload 16.
    assert_eq!(std::mem::size_of::<TorkBatchView>(), 144);
    assert_eq!(std::mem::size_of::<tork_bridge::FrameSummary>(), 40);
    assert_eq!(std::mem::size_of::<tork_bridge::BufferUpload>(), 16);
    assert_eq!(CommandKind::BufferUploadBatch as u32, 4);
    assert_eq!(CommandKind::from_u32(4), Some(CommandKind::BufferUploadBatch));
}
