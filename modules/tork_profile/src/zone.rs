//! RAII scoped zones: create a guard, the zone ends when it drops
//! (including on early return / panic unwind).

use crate::profiler::Profiler;
use std::cell::Cell;

thread_local! {
    /// Nesting depth of zones on this thread, recorded on each zone
    /// so trace viewers (and humans) can see the hierarchy even
    /// though zones are stored as flat completed spans.
    static DEPTH: Cell<u32> = const { Cell::new(0) };
}

/// A live scoped zone. Dropping it records the zone.
pub struct ZoneGuard<'a> {
    profiler: &'a Profiler,
    name: &'static str,
    /// `None` when the profiler was disabled at creation: the guard
    /// is then a no-op and records nothing.
    start_ns: Option<u64>,
    depth: u32,
    #[cfg(feature = "tracy")]
    _tracy_span: Option<tracy_client::Span>,
}

impl<'a> ZoneGuard<'a> {
    pub fn new(profiler: &'a Profiler, name: &'static str) -> Self {
        if !profiler.is_enabled() {
            return ZoneGuard {
                profiler,
                name,
                start_ns: None,
                depth: 0,
                #[cfg(feature = "tracy")]
                _tracy_span: None,
            };
        }
        let depth = DEPTH.with(|d| {
            let depth = d.get();
            d.set(depth + 1);
            depth
        });
        ZoneGuard {
            profiler,
            name,
            start_ns: Some(profiler.now_ns()),
            depth,
            #[cfg(feature = "tracy")]
            // Runtime &'static str names need the allocating span
            // constructor; the allocation-free span_location! macro
            // only accepts literals. Documented in the README.
            _tracy_span: Some(tracy_client::Client::start().span_alloc(
                Some(name),
                "",
                file!(),
                line!(),
                0,
            )),
        }
    }
}

impl Drop for ZoneGuard<'_> {
    fn drop(&mut self) {
        if let Some(start_ns) = self.start_ns {
            DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
            let dur_ns = self.profiler.now_ns().saturating_sub(start_ns);
            self.profiler
                .record_zone(self.name, start_ns, dur_ns, self.depth);
        }
    }
}

impl Profiler {
    /// Start a scoped zone on this profiler:
    /// `let _zone = profiler.zone("physics");`
    pub fn zone(&self, name: &'static str) -> ZoneGuard<'_> {
        ZoneGuard::new(self, name)
    }
}
