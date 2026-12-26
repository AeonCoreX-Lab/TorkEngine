//! Animation clips: per-joint keyframe tracks sampled into poses.
//! Tracks are sparse — a joint with no track keeps its rest pose,
//! a track with one key is constant. Keys must be time-sorted
//! (validated on construction); sampling binary-searches the span.

use crate::math::Transform;
use crate::skeleton::Skeleton;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keyframe {
    /// Seconds from clip start.
    pub time: f32,
    pub transform: Transform,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub keys: Vec<Keyframe>,
}

impl Track {
    pub fn sample(&self, time: f32) -> Option<Transform> {
        match self.keys.len() {
            0 => None,
            1 => Some(self.keys[0].transform),
            _ => {
                if time <= self.keys[0].time {
                    return Some(self.keys[0].transform);
                }
                let last = self.keys.len() - 1;
                if time >= self.keys[last].time {
                    return Some(self.keys[last].transform);
                }
                // Binary search for the span containing `time`.
                let mut lo = 0usize;
                let mut hi = last;
                while hi - lo > 1 {
                    let mid = (lo + hi) / 2;
                    if self.keys[mid].time <= time {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                let (a, b) = (self.keys[lo], self.keys[hi]);
                let span = b.time - a.time;
                let t = if span > 1e-8 { (time - a.time) / span } else { 0.0 };
                Some(a.transform.lerp(b.transform, t))
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoopMode {
    Once,
    Loop,
    PingPong,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub name: String,
    /// Seconds; must be > 0.
    pub duration: f32,
    /// One track per joint (same indexing as the skeleton it
    /// targets); may be shorter — missing joints use rest pose.
    pub tracks: Vec<Track>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipError {
    NonPositiveDuration,
    KeysNotSorted { track: usize },
}

impl std::fmt::Display for ClipError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid clip: {self:?}")
    }
}
impl std::error::Error for ClipError {}

impl Clip {
    pub fn new(name: String, duration: f32, tracks: Vec<Track>) -> Result<Clip, ClipError> {
        if !(duration > 0.0) {
            return Err(ClipError::NonPositiveDuration);
        }
        for (i, track) in tracks.iter().enumerate() {
            if track.keys.windows(2).any(|w| w[1].time < w[0].time) {
                return Err(ClipError::KeysNotSorted { track: i });
            }
        }
        Ok(Clip { name, duration, tracks })
    }

    /// Map an arbitrary time into [0, duration] per loop mode.
    pub fn wrap_time(&self, time: f32, mode: LoopMode) -> f32 {
        match mode {
            LoopMode::Once => time.clamp(0.0, self.duration),
            LoopMode::Loop => {
                let t = time.rem_euclid(self.duration);
                // rem_euclid can return duration for tiny negatives
                // after rounding; keep strictly inside for sampling.
                if t >= self.duration { 0.0 } else { t }
            }
            LoopMode::PingPong => {
                let period = self.duration * 2.0;
                let t = time.rem_euclid(period);
                if t <= self.duration {
                    t
                } else {
                    period - t
                }
            }
        }
    }

    /// Sample into a local pose. Joints without keys get the
    /// skeleton rest pose (or identity past the skeleton length).
    pub fn sample(
        &self,
        skeleton: &Skeleton,
        time: f32,
        mode: LoopMode,
        out_local: &mut [Transform],
    ) {
        let t = self.wrap_time(time, mode);
        for (i, out) in out_local.iter_mut().enumerate() {
            *out = self
                .tracks
                .get(i)
                .and_then(|track| track.sample(t))
                .unwrap_or_else(|| skeleton.rest.get(i).copied().unwrap_or_default());
        }
    }
}
