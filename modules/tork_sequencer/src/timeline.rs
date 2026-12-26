//! Timeline assembly, playhead sampling and discrete-event firing.

use crate::math::Transform;
use crate::track::{
    AudioCue, AudioTrack, BlendshapeTrack, CameraState, CameraTrack, EventMarker, EventTrack,
    TransformTrack,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlayMode {
    #[default]
    Clamp,
    Loop,
    PingPong,
}

/// A discrete item crossed by the playhead, in firing order.
#[derive(Clone, Debug, PartialEq)]
pub enum FiredEvent {
    Audio(AudioCue),
    Marker(EventMarker),
}

impl FiredEvent {
    pub fn time(&self) -> f32 {
        match self {
            FiredEvent::Audio(c) => c.time,
            FiredEvent::Marker(m) => m.time,
        }
    }
}

/// Full continuous state of the timeline at one instant.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SampledState {
    /// Normalised timeline time that was sampled.
    pub time: f32,
    pub camera: Option<CameraState>,
    /// (target, transform) per transform track, in track order.
    pub transforms: Vec<(String, Transform)>,
    /// (target, channel, weight) per blendshape track, in track order.
    pub blendshapes: Vec<(String, String, f32)>,
}

#[derive(Clone, Debug, Default)]
pub struct Timeline {
    pub duration: f32,
    pub mode: PlayMode,
    pub camera_track: CameraTrack,
    pub transform_tracks: Vec<TransformTrack>,
    pub blendshape_tracks: Vec<BlendshapeTrack>,
    pub audio_track: AudioTrack,
    pub event_track: EventTrack,
}

impl Timeline {
    pub fn new(duration: f32, mode: PlayMode) -> Self {
        Self { duration: duration.max(0.0), mode, ..Self::default() }
    }

    /// Map an arbitrary playhead time into `[0, duration]` per mode.
    pub fn normalize_time(&self, t: f32) -> f32 {
        if self.duration <= 1e-9 {
            return 0.0;
        }
        match self.mode {
            PlayMode::Clamp => t.clamp(0.0, self.duration),
            PlayMode::Loop => t.rem_euclid(self.duration),
            PlayMode::PingPong => {
                let period = 2.0 * self.duration;
                let m = t.rem_euclid(period);
                if m <= self.duration {
                    m
                } else {
                    period - m
                }
            }
        }
    }

    /// Sample all continuous tracks at playhead time `t`
    /// (normalised per play mode first).
    pub fn sample(&self, t: f32) -> SampledState {
        let time = self.normalize_time(t);
        SampledState {
            time,
            camera: self.camera_track.sample(time),
            transforms: self
                .transform_tracks
                .iter()
                .filter_map(|tr| tr.sample(time).map(|v| (tr.target.clone(), v)))
                .collect(),
            blendshapes: self
                .blendshape_tracks
                .iter()
                .filter_map(|tr| {
                    tr.sample(time).map(|v| (tr.target.clone(), tr.channel.clone(), v))
                })
                .collect(),
        }
    }

    /// Discrete events crossed moving the playhead from `from` to `to`
    /// in *unwrapped* time (`to > from`; both may exceed the duration
    /// in Loop mode, spanning several wraps).
    ///
    /// Interval convention: `(from, to]` — an event exactly at `from`
    /// was already fired by the previous step, an event exactly at
    /// `to` fires now. Chaining consecutive steps therefore fires each
    /// crossing exactly once, in chronological order (audio before
    /// markers at the same instant). In Clamp/PingPong mode times are
    /// clamped to the timeline and no wrap occurs; reverse playback
    /// (`to < from`) fires nothing — scrubbing is silent by design.
    pub fn events_between(&self, from: f32, to: f32) -> Vec<FiredEvent> {
        if to <= from || self.duration <= 1e-9 {
            return Vec::new();
        }
        // (unwrapped firing time, tie-break rank, event)
        let mut hits: Vec<(f32, u8, FiredEvent)> = Vec::new();
        let collect = |hits: &mut Vec<(f32, u8, FiredEvent)>, offset: f32, lo: f32, hi: f32| {
            for cue in self.audio_track.cues() {
                let at = cue.time + offset;
                if at > lo && at <= hi {
                    hits.push((at, 0, FiredEvent::Audio(cue.clone())));
                }
            }
            for marker in self.event_track.markers() {
                let at = marker.time + offset;
                if at > lo && at <= hi {
                    hits.push((at, 1, FiredEvent::Marker(marker.clone())));
                }
            }
        };
        match self.mode {
            PlayMode::Loop => {
                let first_loop = (from / self.duration).floor() as i64;
                let last_loop = (to / self.duration).floor() as i64;
                for l in first_loop..=last_loop {
                    collect(&mut hits, l as f32 * self.duration, from, to);
                }
            }
            PlayMode::Clamp | PlayMode::PingPong => {
                // `from` may be slightly negative (Player's t=0 nudge).
                collect(&mut hits, 0.0, from, to.min(self.duration));
            }
        }
        hits.sort_by(|a, b| {
            a.0.partial_cmp(&b.0)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.1.cmp(&b.1))
        });
        hits.into_iter().map(|(_, _, e)| e).collect()
    }
}

/// Stateful playhead over a timeline.
#[derive(Clone, Debug)]
pub struct Player {
    pub timeline: Timeline,
    /// Unwrapped playhead time (keeps counting past the duration in
    /// Loop mode so event firing stays exactly-once across wraps).
    pub time: f32,
    pub playing: bool,
    pub speed: f32,
    /// Whether the t=0 cues have fired for this run from the start.
    fired_start: bool,
}

impl Player {
    pub fn new(timeline: Timeline) -> Self {
        Self { timeline, time: 0.0, playing: false, speed: 1.0, fired_start: false }
    }

    pub fn play(&mut self) {
        self.playing = true;
    }
    pub fn pause(&mut self) {
        self.playing = false;
    }
    /// Jump without firing events.
    pub fn seek(&mut self, t: f32) {
        self.time = t.max(0.0);
        // Replaying from the very start re-arms the t=0 cues.
        self.fired_start = self.time > 0.0;
    }
    pub fn is_finished(&self) -> bool {
        self.timeline.mode == PlayMode::Clamp && self.time >= self.timeline.duration
    }
    pub fn sample(&self) -> SampledState {
        self.timeline.sample(self.time)
    }

    /// Advance by `dt` seconds (scaled by `speed`), returning the
    /// discrete events crossed. In Clamp mode the playhead stops at
    /// the duration and `playing` clears.
    pub fn advance(&mut self, dt: f32) -> Vec<FiredEvent> {
        if !self.playing || dt <= 0.0 {
            return Vec::new();
        }
        let from = self.time;
        let mut to = from + dt * self.speed.max(0.0);
        if self.timeline.mode == PlayMode::Clamp && to >= self.timeline.duration {
            to = self.timeline.duration;
            self.playing = false;
        }
        self.time = to;
        // The (from, to] convention would skip cues placed exactly at
        // t=0 on the first step; nudge the window open once per run.
        let effective_from = if !self.fired_start && from == 0.0 { -1e-4 } else { from };
        self.fired_start = true;
        self.timeline.events_between(effective_from, to)
    }
}
