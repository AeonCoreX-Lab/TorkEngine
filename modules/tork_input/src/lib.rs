//! tork_input — input layer for TorkEngine (own Rust
//! implementation, zero dependencies).
//!
//! Platform input (Godot's `Input` singleton, gamepads, touch)
//! feeds raw events in; this crate is the game-feel layer between
//! raw events and gameplay code:
//!
//! - [`InputBuffer`]: frame-stamped ring buffer of press/release
//!   events with consume windows — the "jump buffering" pattern: a
//!   press slightly before landing still counts, exactly once.
//! - [`BindingMap`]: action remapping with conflict detection.
//!   Many inputs may drive one action; one input driving two
//!   actions is a conflict unless explicitly allowed to be shared.
//! - [`haptics`]: rumble keyframe curves, a small mixer/player,
//!   adaptive-trigger resistance profiles (DualSense-style modes
//!   as data), all sampled deterministically by time.
//! - [`shaping`]: deadzones (axial and radial) and response
//!   curves for sticks and triggers.
//!
//! Everything is deterministic and clock-free: callers pass frame
//! numbers and timestamps in, which keeps the logic unit-testable
//! and replay-friendly. No device is opened here; platform polling
//! and rumble output stay in the engine wiring.
//!
//! ```rust
//! use tork_input::{ActionId, EventKind, InputBuffer, InputEvent};
//!
//! let jump = ActionId(1);
//! let mut buffer = InputBuffer::new(64);
//! // Player pressed jump at frame 100, just before landing.
//! buffer.push(InputEvent::new(jump, EventKind::Pressed, 100));
//! // Landing code at frame 104 accepts presses up to 6 frames old,
//! // and consuming removes the press so it cannot double-fire.
//! assert!(buffer.consume_press(jump, 104, 6).is_some());
//! assert!(buffer.consume_press(jump, 104, 6).is_none());
//! ```

#![forbid(unsafe_code)]

pub mod buffer;
pub mod haptics;
pub mod remap;
pub mod shaping;

pub use buffer::{ActionId, EventKind, InputBuffer, InputEvent};
pub use haptics::{
    HapticPlayer, RumbleCurve, RumbleKeyframe, RumbleSample, TriggerMode, TriggerProfile,
};
pub use remap::{BindError, BindingMap, Conflict, ConflictPolicy, InputCode};
pub use shaping::{shape_axis, shape_stick, ResponseCurve, ShapingParams};
