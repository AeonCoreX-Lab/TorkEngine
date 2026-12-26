//! Stingers: short musical hits (discovery, danger, victory)
//! triggered on events, optionally quantised to the next beat/bar
//! so they land musically, with cooldown and ducking of the stems.

use crate::transport::{Quantize, Transport};

#[derive(Clone, Debug)]
pub struct Stinger {
    pub name: &'static str,
    pub quantize: Quantize,
    /// Minimum seconds between triggers of this stinger.
    pub cooldown_seconds: f32,
    /// How much stems duck while it plays, in [0,1].
    pub duck_amount: f32,
    pub duration_seconds: f32,
    last_trigger_beat: f64,
}

impl Stinger {
    pub fn new(name: &'static str, quantize: Quantize) -> Self {
        Self {
            name,
            quantize,
            cooldown_seconds: 2.0,
            duck_amount: 0.4,
            duration_seconds: 1.5,
            last_trigger_beat: f64::NEG_INFINITY,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScheduledStinger {
    pub name: &'static str,
    /// Beat position at which it fires.
    pub at_beat: f64,
    pub duck_amount: f32,
    pub duration_seconds: f32,
}

/// Holds pending stingers and releases them when the transport
/// reaches their beat.
#[derive(Default)]
pub struct StingerQueue {
    pending: Vec<ScheduledStinger>,
    /// Beat until which stems are ducked, and by how much.
    duck_until_beat: f64,
    duck_amount: f32,
}

impl StingerQueue {
    pub fn new() -> Self {
        Self::default()
    }

    /// Request a stinger. Returns the scheduled fire beat, or None
    /// when still on cooldown.
    pub fn trigger(&mut self, stinger: &mut Stinger, transport: &Transport) -> Option<f64> {
        let cooldown_beats = stinger.cooldown_seconds as f64 / transport.seconds_per_beat();
        if transport.beat_pos - stinger.last_trigger_beat < cooldown_beats {
            return None;
        }
        let at_beat = transport.quantize_target(stinger.quantize);
        stinger.last_trigger_beat = at_beat;
        self.pending.push(ScheduledStinger {
            name: stinger.name,
            at_beat,
            duck_amount: stinger.duck_amount,
            duration_seconds: stinger.duration_seconds,
        });
        Some(at_beat)
    }

    /// Release stingers whose beat has arrived; updates ducking.
    pub fn poll(&mut self, transport: &Transport) -> Vec<ScheduledStinger> {
        let mut fired = Vec::new();
        let mut i = 0;
        while i < self.pending.len() {
            if self.pending[i].at_beat <= transport.beat_pos {
                let s = self.pending.remove(i);
                let dur_beats = s.duration_seconds as f64 / transport.seconds_per_beat();
                self.duck_until_beat = transport.beat_pos + dur_beats;
                self.duck_amount = s.duck_amount;
                fired.push(s);
            } else {
                i += 1;
            }
        }
        fired
    }

    /// Current stem duck multiplier in [0,1] (1 = no ducking).
    pub fn duck_multiplier(&self, transport: &Transport) -> f32 {
        if transport.beat_pos < self.duck_until_beat {
            1.0 - self.duck_amount.clamp(0.0, 1.0)
        } else {
            1.0
        }
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }
}
