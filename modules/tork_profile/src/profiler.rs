//! The profiler core: clock, enable flag, event ring buffer, frame
//! tracking and counter aggregation. One global instance is provided
//! for game code; tests and tools can create their own instances.

use crate::event::{Event, EventKind, RingBuffer};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

/// Aggregated statistics for one named counter.
#[derive(Clone, Copy, Debug)]
pub struct CounterStats {
    pub last: f64,
    pub min: f64,
    pub max: f64,
    pub sum: f64,
    pub count: u64,
}

impl CounterStats {
    fn new(value: f64) -> Self {
        CounterStats {
            last: value,
            min: value,
            max: value,
            sum: value,
            count: 1,
        }
    }
    fn record(&mut self, value: f64) {
        self.last = value;
        self.min = self.min.min(value);
        self.max = self.max.max(value);
        self.sum += value;
        self.count += 1;
    }
    pub fn mean(&self) -> f64 {
        self.sum / self.count.max(1) as f64
    }
}

struct Inner {
    events: RingBuffer,
    counters: HashMap<&'static str, CounterStats>,
    frame_index: u64,
    last_frame_ns: Option<u64>,
}

pub struct Profiler {
    start: Instant,
    enabled: AtomicBool,
    inner: Mutex<Inner>,
}

impl Profiler {
    /// `capacity` bounds stored events (see [`RingBuffer`]).
    pub fn new(capacity: usize) -> Self {
        Profiler {
            start: Instant::now(),
            enabled: AtomicBool::new(true),
            inner: Mutex::new(Inner {
                events: RingBuffer::new(capacity),
                counters: HashMap::new(),
                frame_index: 0,
                last_frame_ns: None,
            }),
        }
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
    }
    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub fn now_ns(&self) -> u64 {
        self.start.elapsed().as_nanos() as u64
    }

    /// Record a completed zone. Called by `ZoneGuard` on drop; also
    /// usable directly for manually-timed spans.
    pub fn record_zone(&self, name: &'static str, start_ns: u64, dur_ns: u64, depth: u32) {
        if !self.is_enabled() {
            return;
        }
        let event = Event {
            name,
            start_ns,
            thread_id: current_thread_id(),
            kind: EventKind::Zone { dur_ns, depth },
        };
        self.inner.lock().unwrap().events.push(event);
    }

    /// Mark a frame boundary (call once per frame, Tracy-style).
    /// Returns the frame index. The recorded duration is the time
    /// since the previous marker — i.e. the previous frame's length.
    pub fn frame_mark(&self) -> u64 {
        #[cfg(feature = "tracy")]
        tracy_client::Client::start().frame_mark();
        if !self.is_enabled() {
            return self.inner.lock().unwrap().frame_index;
        }
        let now = self.now_ns();
        let mut inner = self.inner.lock().unwrap();
        let dur_ns = inner.last_frame_ns.map(|last| now - last).unwrap_or(0);
        inner.last_frame_ns = Some(now);
        let index = inner.frame_index;
        inner.frame_index += 1;
        inner.events.push(Event {
            name: "frame",
            start_ns: now,
            thread_id: current_thread_id(),
            kind: EventKind::Frame { index, dur_ns },
        });
        index
    }

    /// Record a counter sample (draw calls, entity count, ...).
    pub fn counter(&self, name: &'static str, value: f64) {
        #[cfg(feature = "tracy")]
        tracy_plot(name, value);
        if !self.is_enabled() {
            return;
        }
        let mut inner = self.inner.lock().unwrap();
        inner
            .counters
            .entry(name)
            .and_modify(|s| s.record(value))
            .or_insert_with(|| CounterStats::new(value));
        inner.events.push(Event {
            name,
            start_ns: self.now_ns(),
            thread_id: current_thread_id(),
            kind: EventKind::Counter { value },
        });
    }

    pub fn counter_stats(&self, name: &str) -> Option<CounterStats> {
        self.inner.lock().unwrap().counters.get(name).copied()
    }

    pub fn frame_count(&self) -> u64 {
        self.inner.lock().unwrap().frame_index
    }

    pub fn event_count(&self) -> usize {
        self.inner.lock().unwrap().events.len()
    }

    pub fn dropped_events(&self) -> u64 {
        self.inner.lock().unwrap().events.dropped()
    }

    /// Snapshot of stored events, oldest first.
    pub fn events(&self) -> Vec<Event> {
        self.inner.lock().unwrap().events.iter().copied().collect()
    }

    /// Drop all stored events and counter stats (frame index keeps
    /// counting, so frame numbers stay monotonic across captures).
    pub fn clear(&self) {
        let mut inner = self.inner.lock().unwrap();
        inner.events.clear();
        inner.counters.clear();
        inner.last_frame_ns = None;
    }
}

/// Small stable integer id per thread (1, 2, 3, ... in first-use
/// order), for trace export. Thread 0 is reserved for frame markers
/// in the export.
pub fn current_thread_id() -> u32 {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    thread_local! {
        static ID: u32 = NEXT.fetch_add(1, Ordering::Relaxed);
    }
    ID.with(|id| *id)
}

/// The process-wide profiler used by the macros. Capacity 65 536
/// events (a few MB worst case, bounded).
pub fn global() -> &'static Profiler {
    static GLOBAL: OnceLock<Profiler> = OnceLock::new();
    GLOBAL.get_or_init(|| {
        #[cfg(feature = "tracy")]
        tracy_client::Client::start();
        Profiler::new(65_536)
    })
}

/// Forward a counter sample to Tracy as a plot point. Plot names
/// must be null-terminated and live forever, so each distinct name
/// is leaked once and cached (bounded by the number of distinct
/// counter names, which are `&'static str` by construction).
#[cfg(feature = "tracy")]
fn tracy_plot(name: &'static str, value: f64) {
    use std::collections::HashMap as Map;
    static CACHE: Mutex<Option<Map<&'static str, tracy_client::PlotName>>> = Mutex::new(None);
    let plot_name = {
        let mut cache = CACHE.lock().unwrap();
        let cache = cache.get_or_insert_with(Map::new);
        *cache
            .entry(name)
            .or_insert_with(|| tracy_client::PlotName::new_leak(name.to_string()))
    };
    tracy_client::Client::start().plot(plot_name, value);
}
