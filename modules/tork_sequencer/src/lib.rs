//! tork_sequencer — multi-track cinematic sequencer for TorkEngine.
//!
//! A [`Timeline`] holds typed tracks: camera cuts (with optional
//! cross-fade), transform keyframes (position / quaternion rotation /
//! scale, per-segment easing), facial blendshape weight keyframes,
//! audio cues, and particle/event markers. Continuous tracks are
//! sampled at any playhead time; discrete cues/markers fire exactly
//! once per crossing via [`Timeline::events_between`] or the stateful
//! [`Player`]. Play modes: clamp, loop (events keep firing across
//! wraps), ping-pong (sampling only — reverse legs are silent).
//!
//! Honest limits: no editor, no serialisation format, no audio or
//! particle playback (cues/markers are handed to the game), no
//! sub-track nesting or time dilation curves beyond `Player::speed`.

pub mod easing;
pub mod math;
pub mod timeline;
pub mod track;

pub use easing::Easing;
pub use math::{Quat, Transform, Vec3};
pub use timeline::{FiredEvent, PlayMode, Player, SampledState, Timeline};
pub use track::{
    AudioCue, AudioTrack, BlendshapeTrack, CameraCut, CameraState, CameraTrack, EventMarker,
    EventTrack, FloatKey, MarkerKind, TransformKey, TransformTrack,
};
