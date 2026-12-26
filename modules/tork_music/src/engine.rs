//! The interactive music engine tying it together: transport +
//! stem mixer + stinger queue + a pending beat-synced transition
//! (e.g. explore -> combat) that fires on a bar boundary.

use crate::stems::StemMixer;
use crate::stinger::{ScheduledStinger, Stinger, StingerQueue};
use crate::transport::{Quantize, Transport};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MusicState {
    Explore,
    Tension,
    Combat,
    Victory,
    Custom(u16),
}

impl MusicState {
    /// Default intensity each state drives the stems to.
    pub fn default_intensity(self) -> f32 {
        match self {
            MusicState::Explore => 0.15,
            MusicState::Tension => 0.45,
            MusicState::Combat => 0.9,
            MusicState::Victory => 0.6,
            MusicState::Custom(_) => 0.5,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct EngineEvents {
    pub transitioned_to: Option<MusicState>,
}

pub struct MusicEngine {
    pub transport: Transport,
    pub mixer: StemMixer,
    pub stingers: StingerQueue,
    pub state: MusicState,
    pending: Option<(MusicState, f64)>, // state, fire beat
}

impl MusicEngine {
    pub fn new(bpm: f32, beats_per_bar: u32, mixer: StemMixer) -> Self {
        Self {
            transport: Transport::new(bpm, beats_per_bar),
            mixer,
            stingers: StingerQueue::new(),
            state: MusicState::Explore,
            pending: None,
        }
    }

    /// Request a state change, quantised (default: next bar).
    /// The intensity target only moves when the boundary hits.
    pub fn request_state(&mut self, state: MusicState, quantize: Quantize) {
        if state == self.state && self.pending.is_none() {
            return;
        }
        let at = self.transport.quantize_target(quantize);
        self.pending = Some((state, at));
    }

    pub fn pending_state(&self) -> Option<MusicState> {
        self.pending.map(|(s, _)| s)
    }

    pub fn trigger_stinger(&mut self, stinger: &mut Stinger) -> Option<f64> {
        self.stingers.trigger(stinger, &self.transport)
    }

    /// Advance time; returns events plus any stingers that fired.
    pub fn update(&mut self, dt_seconds: f32) -> (EngineEvents, Vec<ScheduledStinger>) {
        self.transport.advance(dt_seconds);
        let mut events = EngineEvents::default();
        if let Some((state, at_beat)) = self.pending {
            if self.transport.beat_pos >= at_beat {
                self.state = state;
                self.mixer.set_intensity(state.default_intensity());
                self.pending = None;
                events.transitioned_to = Some(state);
            }
        }
        let fired = self.stingers.poll(&self.transport);
        self.mixer.update(dt_seconds);
        (events, fired)
    }

    /// Effective stem gains including stinger ducking.
    pub fn output_gains(&self) -> Vec<(&'static str, f32)> {
        let duck = self.stingers.duck_multiplier(&self.transport);
        self.mixer.gains().into_iter().map(|(n, g)| (n, g * duck)).collect()
    }
}
