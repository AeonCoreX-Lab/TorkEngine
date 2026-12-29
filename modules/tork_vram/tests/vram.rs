use tork_bridge::{Bridge, BufferCapacities, CommandKind};
use tork_ecs_core::World;
use tork_vram::{
    queue_plan_to_bridge, BufferLayout, BufferedMirror, Buffering, CpuSink, DirtyRanges, EcsMirror,
    MirrorConfig, VramError,
};

fn mirror(stride: usize, buffering: Buffering) -> BufferedMirror {
    BufferedMirror::new(MirrorConfig::new(
        BufferLayout::new(stride, 4, 4).with_merge_gap(0),
        buffering,
        42,
    ))
    .unwrap()
}

fn elem(v: u32) -> [u8; 16] {
    let mut b = [0u8; 16];
    b[..4].copy_from_slice(&v.to_le_bytes());
    b
}

/// Plan + apply to CPU sink + commit + complete, one frame.
fn frame(m: &mut BufferedMirror, sink: &mut CpuSink, budget: Option<usize>) {
    let plan = m.plan_upload(budget).unwrap();
    sink.apply(m, &plan);
    let slot = plan.slot;
    m.commit_plan(&plan).unwrap();
    m.complete_fence(plan.fence);
    assert!(sink.verify(m, slot), "slot {slot} diverged from staging");
}

#[test]
fn dirty_ranges_coalesce_and_clip() {
    let mut d = DirtyRanges::new(64);
    d.insert(0, 16);
    d.insert(80, 96); // gap 64 -> coalesces
    assert_eq!(d.ranges().len(), 1);
    assert_eq!(d.total_bytes(), 96);
    d.insert(1000, 1016);
    assert_eq!(d.ranges().len(), 2);
    d.clip(90);
    assert_eq!(d.total_bytes(), 90);
    d.subtract(&[tork_vram::ByteRange::new(16, 32)]);
    assert_eq!(d.ranges().len(), 2, "subtract splits a range");
    assert_eq!(d.total_bytes(), 74);
}

#[test]
fn layout_validation_is_loud() {
    let bad = MirrorConfig::new(BufferLayout::new(0, 4, 4), Buffering::Double, 1);
    assert_eq!(BufferedMirror::new(bad).err(), Some(VramError::ZeroStride));
    let bad = MirrorConfig::new(BufferLayout::new(16, 3, 4), Buffering::Double, 1);
    assert!(matches!(
        BufferedMirror::new(bad).err(),
        Some(VramError::BadAlignment { .. })
    ));
    let bad = MirrorConfig::new(BufferLayout::new(18, 4, 4), Buffering::Double, 1);
    assert!(matches!(
        BufferedMirror::new(bad).err(),
        Some(VramError::StrideNotAligned { .. })
    ));
}

#[test]
fn only_changed_ranges_upload() {
    let mut m = mirror(16, Buffering::Double);
    let mut sink = CpuSink::new(2, 16);
    for i in 0..100 {
        m.push_bytes(&elem(i)).unwrap();
    }
    // First frame per slot is a full upload (slot never allocated).
    let plan = m.plan_upload(None).unwrap();
    assert!(plan.realloc && plan.full_upload);
    assert_eq!(plan.upload_bytes, 1600);
    sink.apply(&m, &plan);
    m.commit_plan(&plan).unwrap();
    m.complete_fence(plan.fence);
    frame(&mut m, &mut sink, None); // slot 1 full

    // One element changes: both slots owe exactly 16 bytes.
    assert!(m.write_bytes(50, &elem(999)).unwrap());
    assert!(
        !m.write_bytes(51, &elem(51)).unwrap(),
        "identical write dirties nothing"
    );
    for _ in 0..2 {
        let plan = m.plan_upload(None).unwrap();
        assert_eq!(plan.upload_bytes, 16);
        assert_eq!(plan.copies.len(), 1);
        assert_eq!(plan.copies[0].dst_offset, 50 * 16);
        sink.apply(&m, &plan);
        m.commit_plan(&plan).unwrap();
        m.complete_fence(plan.fence);
    }
    // Nothing changed: empty plans.
    let plan = m.plan_upload(None).unwrap();
    assert!(plan.is_empty() && plan.upload_bytes == 0);
    assert_eq!(m.stats().uploaded_bytes, 1600 * 2 + 32);
}

#[test]
fn double_buffer_slot_busy_until_fence_completes() {
    let mut m = mirror(16, Buffering::Double);
    m.push_bytes(&elem(1)).unwrap();
    let p0 = m.plan_upload(None).unwrap();
    m.commit_plan(&p0).unwrap();
    let p1 = m.plan_upload(None).unwrap();
    m.commit_plan(&p1).unwrap();
    // Both slots in flight: planning must refuse, not overwrite.
    assert!(matches!(
        m.plan_upload(None),
        Err(VramError::SlotBusy { slot: 0, .. })
    ));
    assert_eq!(m.stats().slot_busy_rejections, 1);
    m.complete_fence(p0.fence);
    let p2 = m.plan_upload(None).unwrap();
    assert_eq!(p2.slot, 0);
    m.commit_plan(&p2).unwrap();
    // Slot 1 still in flight.
    assert!(matches!(
        m.plan_upload(None),
        Err(VramError::SlotBusy { slot: 1, .. })
    ));
    m.complete_all();
    assert!(m.plan_upload(None).is_ok());
}

#[test]
fn triple_buffer_gives_extra_frame_of_slack() {
    let mut m = mirror(16, Buffering::Triple);
    m.push_bytes(&elem(1)).unwrap();
    for expected_slot in 0..3 {
        let plan = m.plan_upload(None).unwrap();
        assert_eq!(plan.slot, expected_slot);
        m.commit_plan(&plan).unwrap();
    }
    assert!(matches!(
        m.plan_upload(None),
        Err(VramError::SlotBusy { .. })
    ));
}

#[test]
fn budget_defers_without_tearing_elements() {
    let mut m = mirror(16, Buffering::Double);
    let mut sink = CpuSink::new(2, 16);
    for i in 0..10 {
        m.push_bytes(&elem(i)).unwrap();
    }
    frame(&mut m, &mut sink, None);
    frame(&mut m, &mut sink, None);
    for i in 0..10 {
        m.write_bytes(i, &elem(100 + i as u32)).unwrap();
    }
    // Budget 48 = 3 elements; the rest defers, still dirty.
    let plan = m.plan_upload(Some(50)).unwrap();
    assert_eq!(plan.upload_bytes, 48, "split at element boundary");
    assert_eq!(plan.deferred_bytes, 160 - 48);
    sink.apply(&m, &plan);
    m.commit_plan(&plan).unwrap();
    m.complete_fence(plan.fence);
    assert_eq!(
        m.pending_dirty_bytes(),
        160,
        "other slot still owes everything"
    );
    // Drain slot 1 fully, then slot 0's deferred remainder.
    frame(&mut m, &mut sink, None);
    let plan = m.plan_upload(None).unwrap();
    assert_eq!(plan.upload_bytes, 160 - 48);
    sink.apply(&m, &plan);
    m.commit_plan(&plan).unwrap();
    m.complete_fence(plan.fence);
    assert!(sink.verify(&m, 0));
    // Budget below one element with pending dirt is an error,
    // not silent no-progress.
    m.write_bytes(0, &elem(7)).unwrap();
    assert!(matches!(
        m.plan_upload(Some(8)),
        Err(VramError::BudgetTooSmall { .. })
    ));
}

#[test]
fn growth_reallocs_each_slot_once() {
    let mut m = mirror(16, Buffering::Double);
    let mut sink = CpuSink::new(2, 16);
    for i in 0..4 {
        m.push_bytes(&elem(i)).unwrap();
    }
    frame(&mut m, &mut sink, None);
    frame(&mut m, &mut sink, None);
    assert_eq!(m.capacity(), 4);
    m.push_bytes(&elem(4)).unwrap(); // grows to 8
    assert_eq!(m.capacity(), 8);
    for _ in 0..2 {
        let plan = m.plan_upload(None).unwrap();
        assert!(plan.realloc, "each slot reallocs on its next frame");
        assert_eq!(plan.capacity_elements, 8);
        assert_eq!(plan.upload_bytes, 5 * 16, "growth re-uploads live range");
        sink.apply(&m, &plan);
        m.commit_plan(&plan).unwrap();
        m.complete_fence(plan.fence);
        assert!(sink.verify(&m, plan.slot));
    }
    let plan = m.plan_upload(None).unwrap();
    assert!(!plan.realloc && plan.is_empty());
}

#[test]
fn swap_remove_and_truncate_keep_slots_consistent() {
    let mut m = mirror(16, Buffering::Triple);
    let mut sink = CpuSink::new(3, 16);
    for i in 0..6 {
        m.push_bytes(&elem(i)).unwrap();
    }
    for _ in 0..3 {
        frame(&mut m, &mut sink, None);
    }
    assert!(m.swap_remove(1).unwrap(), "last element moves into hole");
    assert_eq!(m.len(), 5);
    assert_eq!(m.element_bytes(1), Some(&elem(5)[..]));
    assert!(!m.swap_remove(4).unwrap(), "removing last moves nothing");
    m.truncate(2);
    assert_eq!(m.len(), 2);
    for _ in 0..3 {
        frame(&mut m, &mut sink, None);
    }
    assert!(matches!(
        m.swap_remove(2),
        Err(VramError::IndexOutOfBounds { .. })
    ));
    assert!(matches!(
        m.write_bytes(0, &[0u8; 8]),
        Err(VramError::ElementSizeMismatch { .. })
    ));
}

#[test]
fn stale_plan_commit_is_rejected() {
    let mut m = mirror(16, Buffering::Double);
    m.push_bytes(&elem(1)).unwrap();
    let plan = m.plan_upload(None).unwrap();
    m.commit_plan(&plan).unwrap();
    assert!(matches!(
        m.commit_plan(&plan),
        Err(VramError::StalePlan { .. })
    ));
}

#[test]
fn bridge_sink_queues_one_upload_batch() {
    let mut m = mirror(16, Buffering::Double);
    for i in 0..10 {
        m.push_bytes(&elem(i)).unwrap();
    }
    let caps = BufferCapacities {
        commands: 8,
        transforms: 0,
        spawns: 0,
        despawns: 0,
        audio_events: 0,
        uploads: 16,
        upload_bytes: 4096,
    };
    let mut bridge = Bridge::with_capacity(caps, 16);
    let plan = m.plan_upload(None).unwrap();
    queue_plan_to_bridge(&m, &plan, bridge.buffer_mut(), true).unwrap();
    let summary = bridge.submit(|view| {
        assert_eq!(view.command_count(), 1);
        let cmd = view.commands().next().unwrap();
        assert_eq!(cmd.kind(), CommandKind::BufferUploadBatch);
        assert_eq!(cmd.upload_byte_count(), 160);
        let bytes = cmd.upload_bytes_at(0).unwrap();
        assert_eq!(&bytes[..16], &elem(0)[..]);
    });
    assert_eq!((summary.uploads, summary.upload_bytes), (1, 160));
    m.commit_plan(&plan).unwrap();
    m.complete_fence(plan.fence);
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Instance {
    pos: [f32; 3],
    scale: f32,
}

fn instance_mirror() -> EcsMirror<Instance, impl Fn(&Instance, &mut [u8])> {
    let mirror = BufferedMirror::new(MirrorConfig::new(
        BufferLayout::new(16, 4, 8).with_merge_gap(0),
        Buffering::Double,
        7,
    ))
    .unwrap();
    EcsMirror::new(mirror, |inst: &Instance, dst: &mut [u8]| {
        let vals = [inst.pos[0], inst.pos[1], inst.pos[2], inst.scale];
        for (i, v) in vals.iter().enumerate() {
            dst[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
    })
}

#[test]
fn ecs_sync_add_update_remove() {
    let mut world = World::new();
    let mut em = instance_mirror();
    let mut sink = CpuSink::new(2, 16);
    let entities: Vec<_> = (0..50)
        .map(|i| {
            world.spawn(Instance {
                pos: [i as f32, 0.0, 0.0],
                scale: 1.0,
            })
        })
        .collect();
    let report = em.sync(&mut world).unwrap();
    assert_eq!((report.added, report.elements), (50, 50));
    frame(em.mirror_mut(), &mut sink, None);
    frame(em.mirror_mut(), &mut sink, None);

    // No changes: sync reports unchanged, plan is empty.
    let report = em.sync(&mut world).unwrap();
    assert_eq!((report.added, report.updated, report.unchanged), (0, 0, 50));
    assert!(em.mirror_mut().plan_upload(None).unwrap().is_empty());

    // Move 3 entities: exactly 3 elements dirty.
    for &e in &entities[..3] {
        let inst = world.get_mut::<Instance>(e).unwrap();
        inst.pos[0] += 10.0;
    }
    let report = em.sync(&mut world).unwrap();
    assert_eq!(report.updated, 3);
    assert_eq!(em.mirror().pending_dirty_bytes(), 3 * 16);
    frame(em.mirror_mut(), &mut sink, None);
    frame(em.mirror_mut(), &mut sink, None);

    // Despawn 10 (including slot-holders): dense, mappings fixed.
    for &e in &entities[..10] {
        world.despawn(e);
    }
    let report = em.sync(&mut world).unwrap();
    assert_eq!((report.removed, report.elements), (10, 40));
    for &e in &entities[10..] {
        let slot = em.slot_of(e).expect("survivor keeps a slot");
        assert_eq!(em.entity_at(slot), Some(e));
        let bytes = em.mirror().element_bytes(slot).unwrap();
        let x = f32::from_le_bytes(bytes[..4].try_into().unwrap());
        let expected = world.get::<Instance>(e).unwrap().pos[0];
        assert_eq!(x, expected);
    }
    frame(em.mirror_mut(), &mut sink, None);
    frame(em.mirror_mut(), &mut sink, None);

    // Respawn reuses the mirror densely.
    let e = world.spawn(Instance {
        pos: [123.0, 0.0, 0.0],
        scale: 2.0,
    });
    let report = em.sync(&mut world).unwrap();
    assert_eq!((report.added, report.elements), (1, 41));
    assert!(em.slot_of(e).is_some());
}

#[test]
fn ecs_sync_despawn_all_and_empty_world() {
    let mut world = World::new();
    let mut em = instance_mirror();
    let report = em.sync(&mut world).unwrap();
    assert_eq!(report.elements, 0);
    let entities: Vec<_> = (0..5)
        .map(|i| {
            world.spawn(Instance {
                pos: [i as f32, 0.0, 0.0],
                scale: 1.0,
            })
        })
        .collect();
    em.sync(&mut world).unwrap();
    for e in entities {
        world.despawn(e);
    }
    let report = em.sync(&mut world).unwrap();
    assert_eq!((report.removed, report.elements), (5, 0));
    assert!(em.mirror().is_empty());
    let plan = em.mirror_mut().plan_upload(None).unwrap();
    assert_eq!(plan.element_count, 0);
    assert_eq!(plan.upload_bytes, 0);
}

#[test]
fn many_frames_stay_byte_exact_under_churn() {
    // Deterministic pseudo-random churn across triple buffering
    // with a tight budget: every committed slot must verify.
    let mut m = mirror(16, Buffering::Triple);
    let mut sink = CpuSink::new(3, 16);
    let mut state = 0x1234_5678u32;
    let mut next = move || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        state >> 16
    };
    for i in 0..200 {
        m.push_bytes(&elem(i)).unwrap();
    }
    for _frame in 0..120 {
        for _ in 0..20 {
            let idx = (next() % 200) as usize;
            m.write_bytes(idx, &elem(next())).unwrap();
        }
        if next() % 4 == 0 && m.len() > 50 {
            let idx = (next() as usize) % m.len();
            m.swap_remove(idx).unwrap();
            m.push_bytes(&elem(next())).unwrap();
        }
        let plan = m.plan_upload(Some(512)).unwrap();
        sink.apply(&m, &plan);
        let slot = plan.slot;
        // Only verify when nothing deferred for this slot: with a
        // budget the slot may legitimately lag staging.
        let complete = plan.deferred_bytes == 0;
        m.commit_plan(&plan).unwrap();
        m.complete_fence(plan.fence);
        if complete {
            assert!(sink.verify(&m, slot));
        }
    }
    // Drain all slots fully; final contents must match staging.
    for _ in 0..3 {
        frame(&mut m, &mut sink, None);
    }
    assert!(m.stats().uploaded_bytes > 0);
    assert!(
        m.stats().deferred_bytes > 0,
        "budget actually deferred work"
    );
}
