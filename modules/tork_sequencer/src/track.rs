//! Track types. Every track keeps its items sorted by time; sampling
//! is a binary search plus interpolation, so it is safe to sample at
//! any time in any order (scrubbing included).

use crate::easing::Easing;
use crate::math::Transform;

/// Insert keeping `items` sorted by the extracted time; an item at an
/// identical time replaces the previous one (last write wins, which is
/// what an editor re-keying a frame expects).
fn insert_sorted<T>(items: &mut Vec<T>, item: T, time: impl Fn(&T) -> f32) {
    let t = time(&item);
    match items.binary_search_by(|i| time(i).partial_cmp(&t).unwrap_or(std::cmp::Ordering::Equal)) {
        Ok(idx) => items[idx] = item,
        Err(idx) => items.insert(idx, item),
    }
}

/// Index of the last item with `time <= t`, if any.
fn last_at_or_before<T>(items: &[T], t: f32, time: impl Fn(&T) -> f32) -> Option<usize> {
    match items.binary_search_by(|i| time(i).partial_cmp(&t).unwrap_or(std::cmp::Ordering::Equal)) {
        Ok(idx) => Some(idx),
        Err(0) => None,
        Err(idx) => Some(idx - 1),
    }
}

// ---------------------------------------------------------------------
// Transform track
// ---------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransformKey {
    pub time: f32,
    pub transform: Transform,
    /// Easing of the segment starting at this key.
    pub easing: Easing,
}

impl TransformKey {
    pub fn new(time: f32, transform: Transform) -> Self {
        Self { time, transform, easing: Easing::Linear }
    }
    pub fn with_easing(mut self, easing: Easing) -> Self {
        self.easing = easing;
        self
    }
}

#[derive(Clone, Debug, Default)]
pub struct TransformTrack {
    pub target: String,
    keys: Vec<TransformKey>,
}

impl TransformTrack {
    pub fn new(target: impl Into<String>) -> Self {
        Self { target: target.into(), keys: Vec::new() }
    }
    pub fn add_key(&mut self, key: TransformKey) {
        insert_sorted(&mut self.keys, key, |k| k.time);
    }
    pub fn keys(&self) -> &[TransformKey] {
        &self.keys
    }
    /// Sample at `t`; holds the first/last value outside the key range.
    pub fn sample(&self, t: f32) -> Option<Transform> {
        let first = self.keys.first()?;
        if t <= first.time {
            return Some(first.transform);
        }
        let idx = last_at_or_before(&self.keys, t, |k| k.time)?;
        let a = self.keys[idx];
        let Some(b) = self.keys.get(idx + 1) else {
            return Some(a.transform);
        };
        let span = b.time - a.time;
        let u = if span > 1e-9 { (t - a.time) / span } else { 1.0 };
        Some(a.transform.lerp(b.transform, a.easing.apply(u)))
    }
}

// ---------------------------------------------------------------------
// Scalar (blendshape / facial weight) track
// ---------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FloatKey {
    pub time: f32,
    pub value: f32,
    pub easing: Easing,
}

impl FloatKey {
    pub fn new(time: f32, value: f32) -> Self {
        Self { time, value, easing: Easing::Linear }
    }
    pub fn with_easing(mut self, easing: Easing) -> Self {
        self.easing = easing;
        self
    }
}

/// One named scalar channel, e.g. a facial blendshape weight
/// (`"smile"`, `"blink_l"`) on a target actor.
#[derive(Clone, Debug, Default)]
pub struct BlendshapeTrack {
    pub target: String,
    pub channel: String,
    keys: Vec<FloatKey>,
}

impl BlendshapeTrack {
    pub fn new(target: impl Into<String>, channel: impl Into<String>) -> Self {
        Self { target: target.into(), channel: channel.into(), keys: Vec::new() }
    }
    pub fn add_key(&mut self, key: FloatKey) {
        insert_sorted(&mut self.keys, key, |k| k.time);
    }
    pub fn keys(&self) -> &[FloatKey] {
        &self.keys
    }
    pub fn sample(&self, t: f32) -> Option<f32> {
        let first = self.keys.first()?;
        if t <= first.time {
            return Some(first.value);
        }
        let idx = last_at_or_before(&self.keys, t, |k| k.time)?;
        let a = self.keys[idx];
        let Some(b) = self.keys.get(idx + 1) else {
            return Some(a.value);
        };
        let span = b.time - a.time;
        let u = if span > 1e-9 { (t - a.time) / span } else { 1.0 };
        Some(a.value + (b.value - a.value) * a.easing.apply(u))
    }
}

// ---------------------------------------------------------------------
// Camera cut track
// ---------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct CameraCut {
    pub time: f32,
    pub camera_id: String,
    /// Cross-fade duration starting at `time`; 0 = hard cut.
    pub blend_duration: f32,
}

impl CameraCut {
    pub fn new(time: f32, camera_id: impl Into<String>) -> Self {
        Self { time, camera_id: camera_id.into(), blend_duration: 0.0 }
    }
    pub fn with_blend(mut self, blend_duration: f32) -> Self {
        self.blend_duration = blend_duration.max(0.0);
        self
    }
}

/// Result of sampling the camera track: the active camera, plus the
/// outgoing camera and blend factor while a cross-fade is running.
#[derive(Clone, Debug, PartialEq)]
pub struct CameraState {
    pub camera_id: String,
    pub previous_camera_id: Option<String>,
    /// 0 = fully previous camera, 1 = fully `camera_id`.
    pub blend: f32,
}

#[derive(Clone, Debug, Default)]
pub struct CameraTrack {
    cuts: Vec<CameraCut>,
}

impl CameraTrack {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn add_cut(&mut self, cut: CameraCut) {
        insert_sorted(&mut self.cuts, cut, |c| c.time);
    }
    pub fn cuts(&self) -> &[CameraCut] {
        &self.cuts
    }
    /// Active camera at `t`: the last cut at or before `t`. `None`
    /// before the first cut (the caller keeps its default camera).
    pub fn sample(&self, t: f32) -> Option<CameraState> {
        let idx = last_at_or_before(&self.cuts, t, |c| c.time)?;
        let cut = &self.cuts[idx];
        let previous = if idx > 0 { Some(self.cuts[idx - 1].camera_id.clone()) } else { None };
        let blend = if cut.blend_duration > 1e-9 && previous.is_some() {
            ((t - cut.time) / cut.blend_duration).clamp(0.0, 1.0)
        } else {
            1.0
        };
        Some(CameraState {
            camera_id: cut.camera_id.clone(),
            previous_camera_id: if blend < 1.0 { previous } else { None },
            blend,
        })
    }
}

// ---------------------------------------------------------------------
// Audio cue + event / particle marker tracks (discrete, fired once)
// ---------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct AudioCue {
    pub time: f32,
    pub clip_id: String,
    pub volume: f32,
    pub pitch: f32,
}

impl AudioCue {
    pub fn new(time: f32, clip_id: impl Into<String>) -> Self {
        Self { time, clip_id: clip_id.into(), volume: 1.0, pitch: 1.0 }
    }
}

#[derive(Clone, Debug, Default)]
pub struct AudioTrack {
    cues: Vec<AudioCue>,
}

impl AudioTrack {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn add_cue(&mut self, cue: AudioCue) {
        // Cues may share a time (layered sounds), so append + stable sort
        // instead of the replace-on-duplicate rule used for keyframes.
        self.cues.push(cue);
        self.cues.sort_by(|a, b| a.time.partial_cmp(&b.time).unwrap_or(std::cmp::Ordering::Equal));
    }
    pub fn cues(&self) -> &[AudioCue] {
        &self.cues
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MarkerKind {
    #[default]
    Event,
    Particle,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EventMarker {
    pub time: f32,
    pub name: String,
    pub kind: MarkerKind,
    /// Free-form payload handed to the game (e.g. an effect id).
    pub payload: String,
}

impl EventMarker {
    pub fn new(time: f32, name: impl Into<String>) -> Self {
        Self { time, name: name.into(), kind: MarkerKind::Event, payload: String::new() }
    }
    pub fn particle(time: f32, name: impl Into<String>) -> Self {
        Self { kind: MarkerKind::Particle, ..Self::new(time, name) }
    }
    pub fn with_payload(mut self, payload: impl Into<String>) -> Self {
        self.payload = payload.into();
        self
    }
}

#[derive(Clone, Debug, Default)]
pub struct EventTrack {
    markers: Vec<EventMarker>,
}

impl EventTrack {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn add_marker(&mut self, marker: EventMarker) {
        self.markers.push(marker);
        self.markers
            .sort_by(|a, b| a.time.partial_cmp(&b.time).unwrap_or(std::cmp::Ordering::Equal));
    }
    pub fn markers(&self) -> &[EventMarker] {
        &self.markers
    }
}
