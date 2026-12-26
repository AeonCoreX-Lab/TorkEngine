use std::alloc::{GlobalAlloc, Layout, System};
use tork_alloc::scratch;
use tork_alloc::{
    Arena, Budget, BudgetSet, FixedPool, FrameScratch, GenerationalAllocator, Handle,
    TrackingAllocator,
};

// ---- arena ----

#[test]
fn arena_allocates_disjoint_aligned_values() {
    let arena = Arena::new(256);
    let a = arena.alloc(11u64);
    let b = arena.alloc(22u64);
    let c = arena.alloc_slice(&[1u32, 2, 3, 4]);
    let s = arena.alloc_str("hello tork");
    assert_eq!(*a, 11);
    assert_eq!(*b, 22);
    assert_eq!(c, &[1, 2, 3, 4]);
    assert_eq!(s, "hello tork");
    *a = 99;
    assert_eq!(*b, 22, "regions must not alias");

    let bytes = arena.alloc_bytes(100, 64).unwrap();
    assert_eq!(bytes.as_ptr() as usize % 64, 0, "alignment honoured");
    assert_eq!(bytes.len(), 100);
}

#[test]
fn arena_grows_past_one_chunk_and_keeps_old_pointers() {
    let arena = Arena::new(128);
    let first = arena.alloc(7u64);
    let first_ptr = first as *const u64;
    for i in 0..1000u64 {
        assert_eq!(*arena.alloc(i), i);
    }
    assert!(arena.stats().chunk_count > 1);
    // SAFETY: chunk buffers never move; reset has not been called.
    assert_eq!(unsafe { *first_ptr }, 7);
}

#[test]
fn arena_reset_and_rewind_reuse_chunks() {
    let mut arena = Arena::new(1024);
    for i in 0..200u64 {
        arena.alloc(i);
    }
    let reserved = arena.reserved_bytes();
    let chunks = arena.stats().chunk_count;
    assert!(arena.used_bytes() > 0);

    arena.reset();
    assert_eq!(arena.used_bytes(), 0);
    for i in 0..200u64 {
        arena.alloc(i);
    }
    assert_eq!(arena.reserved_bytes(), reserved, "no new heap chunks");
    assert_eq!(arena.stats().chunk_count, chunks);

    arena.reset();
    arena.alloc(1u64);
    let mark = arena.mark();
    let used_at_mark = arena.used_bytes();
    arena.alloc_slice(&[0u8; 512]);
    assert!(arena.used_bytes() > used_at_mark);
    arena.rewind(mark);
    assert_eq!(arena.used_bytes(), used_at_mark);
}

#[test]
fn arena_zeroed_and_filled() {
    let mut arena = Arena::new(256);
    {
        let buf = arena.alloc_bytes(64, 8).unwrap();
        buf.fill(0xAB);
    }
    arena.reset();
    let buf = arena.alloc_bytes_zeroed(64, 8).unwrap();
    assert!(buf.iter().all(|&b| b == 0), "zeroed after stale reuse");

    let filled = arena.alloc_filled(10, 3u32);
    assert_eq!(filled, &[3; 10]);
    assert!(arena.alloc_bytes(0, 8).unwrap().is_empty());
    assert_eq!(arena.stats().peak_used_bytes >= arena.used_bytes(), true);
}

// ---- pool ----

#[test]
fn pool_alloc_free_reuse_and_full() {
    let mut pool: FixedPool<String> = FixedPool::new(2);
    assert!(pool.is_empty());
    let a = pool.alloc("a".to_string()).unwrap();
    let b = pool.alloc("b".to_string()).unwrap();
    assert!(pool.is_full());
    assert_eq!(pool.alloc("c".to_string()), Err("c".to_string()));

    assert_eq!(pool.get(a).map(String::as_str), Some("a"));
    assert_eq!(pool.free(a).as_deref(), Some("a"));
    assert_eq!(pool.free(a), None, "double free is a no-op");
    assert_eq!(pool.get(a), None);

    let c = pool.alloc("c".to_string()).unwrap();
    assert_eq!(c, a, "freed slot is reused");
    assert_eq!(pool.len(), 2);
    assert_eq!(pool.iter().count(), 2);
    for (_, v) in pool.iter_mut() {
        v.push('!');
    }
    assert_eq!(pool.get(b).map(String::as_str), Some("b!"));

    pool.clear();
    assert!(pool.is_empty());
    assert_eq!(pool.free_count(), 2);
    assert_eq!(pool.capacity(), 2);
}

// ---- handle ----

#[test]
fn stale_handle_never_resolves_after_reuse() {
    let mut alloc = GenerationalAllocator::new();
    let h1 = alloc.insert("first");
    assert_eq!(alloc.get(h1), Some(&"first"));
    assert_eq!(alloc.remove(h1), Some("first"));
    assert_eq!(alloc.get(h1), None);
    assert_eq!(alloc.remove(h1), None, "double remove is a no-op");

    let h2 = alloc.insert("second");
    assert_eq!(h2.index(), h1.index(), "slot reused");
    assert_ne!(h2.generation(), h1.generation());
    assert_eq!(alloc.get(h1), None, "stale handle must not resolve");
    assert_eq!(alloc.get(h2), Some(&"second"));
    assert!(alloc.contains(h2));
    assert!(!alloc.contains(h1));
    assert!(!alloc.contains(Handle::INVALID));
}

#[test]
fn handle_bits_round_trip_and_iteration() {
    let mut alloc = GenerationalAllocator::with_capacity(4);
    let handles: Vec<Handle> = (0..5).map(|i| alloc.insert(i * 10)).collect();
    for h in &handles {
        assert_eq!(Handle::from_bits(h.to_bits()), *h);
    }
    assert_eq!(alloc.len(), 5);
    assert_eq!(alloc.iter().map(|(_, v)| *v).sum::<i32>(), 100);
    for (_, v) in alloc.iter_mut() {
        *v += 1;
    }
    assert_eq!(alloc.get(handles[2]), Some(&21));

    alloc.clear();
    assert!(alloc.is_empty());
    for h in &handles {
        assert_eq!(alloc.get(*h), None, "clear invalidates all handles");
    }
}

// ---- scratch ----

#[test]
fn scratch_zero_heap_alloc_after_warmup() {
    let mut scratch = FrameScratch::new(2, 4096);
    // Warmup: both buffers reserve their chunks.
    for _ in 0..4 {
        let arena = scratch.begin_frame();
        let buf = arena.alloc_filled(512, 1u64); // 4 KiB per frame
        buf[511] = 9;
    }
    let reserved = scratch.total_reserved_bytes();
    let chunks = scratch.total_chunk_count();
    assert!(reserved > 0);

    for frame in 0..100 {
        let arena = scratch.begin_frame();
        let buf = arena.alloc_filled(512, frame as u64);
        assert_eq!(buf[0], frame as u64);
        assert_eq!(
            scratch.total_reserved_bytes(),
            reserved,
            "frame {frame}: reserved bytes must stay flat after warmup"
        );
        assert_eq!(scratch.total_chunk_count(), chunks);
    }
}

#[test]
fn scratch_previous_frame_data_survives_one_frame() {
    let mut scratch = FrameScratch::new(2, 1024);
    let ptr = {
        let arena = scratch.begin_frame();
        arena.alloc(1234u64) as *const u64
    };
    // Next frame uses the other buffer; previous data still intact.
    {
        let arena = scratch.begin_frame();
        arena.alloc_filled(64, 5u64);
    }
    // SAFETY: double-buffered; the first arena is not reset until the
    // frame after next.
    assert_eq!(unsafe { *ptr }, 1234);
    assert_eq!(scratch.frame(), 2);
}

#[test]
fn thread_local_scratch() {
    scratch::begin_frame();
    let value = scratch::with_scratch(|arena| {
        let v = arena.alloc(77u32);
        *v
    });
    assert_eq!(value, 77);
    assert!(scratch::frame() >= 1);
}

// ---- stats / budgets ----

#[test]
fn budget_denies_over_limit_and_counts_it() {
    let mut budget = Budget::new("textures", 1000);
    assert!(budget.try_reserve(600));
    assert!(!budget.try_reserve(500), "would exceed limit");
    assert_eq!(budget.denied_count(), 1);
    assert_eq!(budget.denied_bytes_total(), 500);
    assert_eq!(budget.current_bytes(), 600);
    assert_eq!(budget.remaining_bytes(), Some(400));
    assert!((budget.utilization() - 0.6).abs() < 1e-9);

    budget.release(600);
    assert_eq!(budget.current_bytes(), 0);
    assert_eq!(budget.peak_bytes(), 600);
    assert!(budget.try_reserve(1000), "exactly at limit is allowed");
}

#[test]
fn budget_guard_releases_on_drop() {
    let mut budget = Budget::new("audio", 256);
    {
        let guard = budget.try_reserve_guard(128).expect("within limit");
        assert_eq!(guard.bytes(), 128);
        assert_eq!(guard.budget().current_bytes(), 128);
    }
    assert_eq!(budget.current_bytes(), 0);
    assert!(budget.try_reserve_guard(257).is_none());

    let mut unlimited = Budget::unlimited("misc");
    assert!(unlimited.try_reserve(u64::MAX / 2));
    assert_eq!(unlimited.remaining_bytes(), None);
}

#[test]
fn budget_set_report() {
    let mut set = BudgetSet::new();
    set.add("textures", 128 * 1024 * 1024);
    set.add("audio", 0);
    assert!(set.get_mut("textures").unwrap().try_reserve(1024 * 1024));
    assert_eq!(set.total_current_bytes(), 1024 * 1024);
    let lines = set.report_lines();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with("textures: 1.0 / 128.0 MiB"), "{}", lines[0]);
    assert!(lines[1].contains("unlimited"), "{}", lines[1]);
    // Re-adding keeps counters, replaces limit.
    set.add("textures", 64 * 1024 * 1024);
    assert_eq!(set.get("textures").unwrap().current_bytes(), 1024 * 1024);
}

#[test]
fn tracking_allocator_counts_alloc_free_realloc() {
    let tracking = TrackingAllocator::new(System);
    let layout = Layout::from_size_align(64, 8).unwrap();
    // SAFETY: layouts are valid and each pointer is freed once with
    // the layout it was allocated (or reallocated) with.
    unsafe {
        let ptr = tracking.alloc(layout);
        assert!(!ptr.is_null());
        let stats = tracking.stats();
        assert_eq!(stats.alloc_count, 1);
        assert_eq!(stats.current_bytes, 64);
        assert_eq!(stats.peak_bytes, 64);

        let ptr = tracking.realloc(ptr, layout, 128);
        assert!(!ptr.is_null());
        let stats = tracking.stats();
        assert_eq!(stats.current_bytes, 128);
        assert_eq!(stats.peak_bytes, 128);

        let layout128 = Layout::from_size_align(128, 8).unwrap();
        tracking.dealloc(ptr, layout128);
        let stats = tracking.stats();
        assert_eq!(stats.current_bytes, 0);
        assert_eq!(stats.alloc_count, 2);
        assert_eq!(stats.free_count, 2);
    }
}

// ---- mimalloc (feature-gated) ----

#[cfg(feature = "mimalloc")]
#[test]
fn mimalloc_wrapper_allocates_and_frees() {
    use tork_alloc::TorkGlobalAlloc;
    let alloc = TorkGlobalAlloc;
    for &(size, align) in &[(1usize, 1usize), (64, 8), (4096, 64), (1 << 20, 16)] {
        let layout = Layout::from_size_align(size, align).unwrap();
        // SAFETY: valid layout; freed once with the same layout.
        unsafe {
            let ptr = alloc.alloc(layout);
            assert!(!ptr.is_null(), "size {size}");
            assert_eq!(ptr as usize % align, 0);
            ptr.write_bytes(0x5A, size);
            let ptr = alloc.realloc(ptr, layout, size * 2);
            assert!(!ptr.is_null());
            let layout2 = Layout::from_size_align(size * 2, align).unwrap();
            alloc.dealloc(ptr, layout2);
        }
    }
    // Zeroed allocation really is zeroed.
    let layout = Layout::from_size_align(256, 8).unwrap();
    // SAFETY: valid layout; freed once with the same layout.
    unsafe {
        let ptr = alloc.alloc_zeroed(layout);
        assert!(!ptr.is_null());
        assert!((0..256).all(|i| *ptr.add(i) == 0));
        alloc.dealloc(ptr, layout);
    }
}

#[cfg(feature = "mimalloc")]
#[test]
fn mimalloc_inside_tracking_allocator() {
    use tork_alloc::TorkGlobalAlloc;
    let tracking = TrackingAllocator::new(TorkGlobalAlloc);
    let layout = Layout::from_size_align(512, 8).unwrap();
    // SAFETY: valid layout; freed once with the same layout.
    unsafe {
        let ptr = tracking.alloc(layout);
        assert!(!ptr.is_null());
        assert_eq!(tracking.stats().current_bytes, 512);
        tracking.dealloc(ptr, layout);
        assert_eq!(tracking.stats().current_bytes, 0);
    }
}
