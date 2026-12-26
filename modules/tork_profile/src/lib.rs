//! tork_profile — Tracy-style profiling for TorkEngine (own Rust
//! implementation, zero dependencies by default).
//!
//! Frame markers, RAII scoped zones, named counters and a bounded
//! ring-buffer event log, exportable as Chrome Trace JSON
//! (`chrome://tracing` / Perfetto). The optional `tracy` Cargo
//! feature additionally forwards everything to a real Tracy server
//! via the `tracy-client` crate; it is off by default.
//!
//! ```ignore
//! use tork_profile::{profile_counter, profile_frame, profile_zone};
//!
//! fn frame() {
//!     profile_frame!();
//!     {
//!         profile_zone!("physics");
//!         // ... work ...
//!     }
//!     profile_counter!("draw_calls", 128.0);
//! }
//! // Later: std::fs::write("trace.json",
//! //     tork_profile::global().export_chrome_trace()).unwrap();
//! ```
//!
//! Honest status: this is a lightweight in-process profiler, not a
//! Tracy replacement — no sampling, no GPU zones, no live server
//! protocol of its own (that is what the `tracy` feature is for),
//! no allocation tracking. Zone recording takes a mutex and a clock
//! read; measured overhead is in the README. Names must be
//! `&'static str` (no per-zone string allocation, ever).

pub mod event;
pub mod export;
pub mod profiler;
pub mod zone;

pub use event::{Event, EventKind, RingBuffer};
pub use export::export_chrome_trace;
pub use profiler::{global, CounterStats, Profiler};
pub use zone::ZoneGuard;

/// Scoped zone on the global profiler. The zone ends at the end of
/// the enclosing scope.
#[macro_export]
macro_rules! profile_zone {
    ($name:expr) => {
        let _tork_profile_zone = $crate::ZoneGuard::new($crate::global(), $name);
    };
}

/// Frame boundary marker on the global profiler.
#[macro_export]
macro_rules! profile_frame {
    () => {
        $crate::global().frame_mark()
    };
}

/// Counter sample on the global profiler.
#[macro_export]
macro_rules! profile_counter {
    ($name:expr, $value:expr) => {
        $crate::global().counter($name, $value)
    };
}
