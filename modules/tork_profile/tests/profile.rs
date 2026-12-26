use std::time::Duration;
use tork_profile::{EventKind, Profiler};

#[test]
fn zone_records_duration_and_nesting() {
    let p = Profiler::new(1024);
    {
        let _outer = p.zone("outer");
        std::thread::sleep(Duration::from_millis(2));
        {
            let _inner = p.zone("inner");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    let events = p.events();
    assert_eq!(events.len(), 2);
    // Inner completes (and is stored) before outer.
    assert_eq!(events[0].name, "inner");
    assert_eq!(events[1].name, "outer");
    let (inner_dur, inner_depth) = match events[0].kind {
        EventKind::Zone { dur_ns, depth } => (dur_ns, depth),
        k => panic!("expected zone, got {k:?}"),
    };
    let (outer_dur, outer_depth) = match events[1].kind {
        EventKind::Zone { dur_ns, depth } => (dur_ns, depth),
        k => panic!("expected zone, got {k:?}"),
    };
    assert!(inner_dur >= 1_000_000, "inner zone too short: {inner_dur}ns");
    assert!(outer_dur > inner_dur, "outer must contain inner");
    assert_eq!(outer_depth, 0);
    assert_eq!(inner_depth, 1);
    assert!(events[1].start_ns <= events[0].start_ns);
}

#[test]
fn frame_markers_track_index_and_duration() {
    let p = Profiler::new(1024);
    assert_eq!(p.frame_mark(), 0);
    std::thread::sleep(Duration::from_millis(3));
    assert_eq!(p.frame_mark(), 1);
    assert_eq!(p.frame_count(), 2);
    let events = p.events();
    match events[0].kind {
        EventKind::Frame { index, dur_ns } => {
            assert_eq!(index, 0);
            assert_eq!(dur_ns, 0, "first frame has no predecessor");
        }
        k => panic!("expected frame, got {k:?}"),
    }
    match events[1].kind {
        EventKind::Frame { index, dur_ns } => {
            assert_eq!(index, 1);
            assert!(dur_ns >= 3_000_000, "frame duration too short: {dur_ns}ns");
        }
        k => panic!("expected frame, got {k:?}"),
    }
}

#[test]
fn counters_aggregate_stats() {
    let p = Profiler::new(1024);
    p.counter("draw_calls", 100.0);
    p.counter("draw_calls", 300.0);
    p.counter("draw_calls", 200.0);
    let stats = p.counter_stats("draw_calls").expect("counter exists");
    assert_eq!(stats.count, 3);
    assert_eq!(stats.last, 200.0);
    assert_eq!(stats.min, 100.0);
    assert_eq!(stats.max, 300.0);
    assert_eq!(stats.mean(), 200.0);
    assert!(p.counter_stats("nonexistent").is_none());
    assert_eq!(p.event_count(), 3, "each sample is also an event");
}

#[test]
fn ring_buffer_overwrites_oldest_and_counts_drops() {
    let p = Profiler::new(8);
    for _ in 0..20 {
        let _zone = p.zone("spam");
    }
    assert_eq!(p.event_count(), 8, "capacity is a hard bound");
    assert_eq!(p.dropped_events(), 12);
    // Oldest-first order is preserved after wrap-around.
    let events = p.events();
    for pair in events.windows(2) {
        assert!(pair[0].start_ns <= pair[1].start_ns);
    }
}

#[test]
fn disabled_profiler_records_nothing() {
    let p = Profiler::new(1024);
    p.set_enabled(false);
    {
        let _zone = p.zone("off");
    }
    p.counter("off", 1.0);
    p.frame_mark();
    assert_eq!(p.event_count(), 0);
    assert!(p.counter_stats("off").is_none());
    p.set_enabled(true);
    {
        let _zone = p.zone("on");
    }
    assert_eq!(p.event_count(), 1);
}

#[test]
fn chrome_trace_export_shape_and_escaping() {
    let p = Profiler::new(1024);
    p.frame_mark();
    {
        let _zone = p.zone("physics \"step\" \\o/");
    }
    p.counter("entities", 42.0);
    p.counter("bad", f64::NAN);
    let json = p.export_chrome_trace();
    assert!(json.starts_with("{\"traceEvents\":["));
    assert!(json.ends_with("]}"));
    assert!(json.contains("\"ph\":\"X\""), "zone event: {json}");
    assert!(json.contains("\"ph\":\"i\""), "frame event: {json}");
    assert!(json.contains("\"ph\":\"C\""), "counter event: {json}");
    assert!(json.contains("\\\"step\\\""), "quotes escaped: {json}");
    assert!(json.contains("\\\\o/"), "backslash escaped: {json}");
    assert!(!json.contains("NaN"), "JSON has no NaN: {json}");
    // Balanced braces/brackets outside strings is a cheap sanity net.
    assert_eq!(json.matches('{').count(), json.matches('}').count());
}

#[test]
fn multithread_zones_get_distinct_thread_ids() {
    let p = std::sync::Arc::new(Profiler::new(4096));
    let handles: Vec<_> = (0..4)
        .map(|_| {
            let p = p.clone();
            std::thread::spawn(move || {
                for _ in 0..50 {
                    let _zone = p.zone("worker");
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    let events = p.events();
    assert_eq!(events.len(), 200);
    let mut tids: Vec<u32> = events.iter().map(|e| e.thread_id).collect();
    tids.sort_unstable();
    tids.dedup();
    assert_eq!(tids.len(), 4, "one tid per worker thread");
}

#[test]
fn macros_use_global_profiler() {
    tork_profile::global().clear();
    tork_profile::profile_frame!();
    {
        tork_profile::profile_zone!("macro_zone");
    }
    tork_profile::profile_counter!("macro_counter", 7.0);
    let names: Vec<&str> = tork_profile::global()
        .events()
        .iter()
        .map(|e| e.name)
        .collect();
    assert!(names.contains(&"frame"), "{names:?}");
    assert!(names.contains(&"macro_zone"), "{names:?}");
    assert!(names.contains(&"macro_counter"), "{names:?}");
}

#[test]
fn clear_keeps_frame_index_monotonic() {
    let p = Profiler::new(64);
    p.frame_mark();
    p.frame_mark();
    p.clear();
    assert_eq!(p.event_count(), 0);
    assert_eq!(p.frame_mark(), 2, "frame numbers never go backwards");
}
