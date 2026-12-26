//! tork_replay — match replay and low-latency client layer for
//! TorkEngine.
//!
//! - [`recording`]: match replay recording — input/state/marker
//!   record stream with compact binary encode/decode round-trip,
//!   CRC integrity, and observer playback queries (seek snapshot,
//!   inputs at tick, markers).
//! - [`observer`]: observer free camera (look, fly, smoothed follow,
//!   look-at) and x-ray outline selection logic (mode, team colour,
//!   range, nearest-first).
//! - [`input_queue`]: low-latency input queue (sub-frame polling
//!   timestamps, freshest-sample-wins with look-delta summing,
//!   depth limiter) and anti-lag frame pacing (render-queue depth
//!   limiter, wait/drop-stale decisions).
//! - [`voice`]: voice packet framing at Opus frame durations
//!   (2.5–60 ms, RFC 6716) — packetizer, silence/DTX flagging,
//!   sequence/timestamp headers, jitter buffer. **No codec**: the
//!   payload is opaque; plug a real Opus encoder into the slot.
//! - [`codec`]: varint/zigzag/quantisation/CRC-32 primitives.
//!
//! Zero external dependencies (std only), MIT (AeonCoreX). Design
//! follows the primary sources cited in the README (Riot, Valve,
//! NVIDIA, IETF RFCs, Gaffer On Games); all code is TorkEngine's own.
//!
//! ```rust
//! use tork_replay::recording::{Record, Recorder, Replay};
//!
//! let mut rec = Recorder::new(128);
//! rec.push(Record::Marker { tick: 0, label: "round_start".into() });
//! rec.push(Record::Input {
//!     player: 1, tick: 0, buttons: 1, move_x: 0, move_y: 127,
//!     yaw_deg: 45.0, pitch_deg: 0.0,
//! });
//! let replay = Replay::decode(&rec.encode()).unwrap();
//! assert_eq!(replay.records.len(), 2);
//! assert_eq!(replay.markers(), vec![(0, "round_start")]);
//! ```

pub mod codec;
pub mod input_queue;
pub mod observer;
pub mod recording;
pub mod voice;

pub use input_queue::{FramePacer, InputQueue, InputSample, PaceDecision};
pub use observer::{
    select_xray_outlines, FreeCamera, Outline, OutlineCandidate, OutlineColor, XrayMode,
};
pub use recording::{EntityState, Record, Recorder, Replay, ReplayError};
pub use voice::{FrameDuration, JitterBuffer, VoicePacket, VoicePacketizer};
