//! tork_soundfont — optional SoundFont/MIDI synthesis.
//!
//! Why this module exists: the always-available audio tiers
//! (own synth in `tork_synth`, SoLoud sample mixing, libpd
//! patches, Steam Audio spatialisation) none of them render
//! SoundFont instruments from MIDI notes. FluidSynth does, so
//! it fills a real gap rather than duplicating a tier.
//!
//! Licence guardrail: FluidSynth is LGPL-2.1-or-later. It is
//! therefore compile-time opt-in only (feature
//! `fluidsynth-ffi`, never default), dynamically linked only
//! (see build.rs), and never part of the MIT core or a
//! closed-source game build unless that build deliberately
//! enables it and ships the LGPL notices + relinking path.
//!
//! The pure-Rust part (MIDI event scheduling below) is always
//! available and tested without the native library.

pub mod fluid_ffi;

/// True when built with the native FluidSynth path.
pub const fn available() -> bool {
    cfg!(feature = "fluidsynth-ffi")
}

/// One scheduled MIDI event, in sample frames from render start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MidiEvent {
    ProgramChange { channel: u8, program: u8 },
    NoteOn { channel: u8, key: u8, velocity: u8 },
    NoteOff { channel: u8, key: u8 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScheduledEvent {
    pub at_frame: u64,
    pub event: MidiEvent,
}

/// Deterministic MIDI scheduler: events are kept sorted by
/// frame, ties broken by insertion order (stable), so a score
/// renders identically on every run and platform.
#[derive(Default)]
pub struct Scheduler {
    events: Vec<ScheduledEvent>,
    seq: Vec<u64>,
    next_seq: u64,
}

impl Scheduler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, at_frame: u64, event: MidiEvent) {
        // Clamp to MIDI ranges instead of emitting invalid bytes
        // downstream: channels 0-15, keys/programs/velocity 0-127.
        let event = match event {
            MidiEvent::ProgramChange { channel, program } => MidiEvent::ProgramChange {
                channel: channel.min(15),
                program: program.min(127),
            },
            MidiEvent::NoteOn { channel, key, velocity } => MidiEvent::NoteOn {
                channel: channel.min(15),
                key: key.min(127),
                velocity: velocity.clamp(1, 127),
            },
            MidiEvent::NoteOff { channel, key } => MidiEvent::NoteOff {
                channel: channel.min(15),
                key: key.min(127),
            },
        };
        self.events.push(ScheduledEvent { at_frame, event });
        self.seq.push(self.next_seq);
        self.next_seq += 1;
    }

    /// Convenience: schedule a note with a duration in frames.
    pub fn note(&mut self, at_frame: u64, duration_frames: u64, channel: u8, key: u8, velocity: u8) {
        self.push(at_frame, MidiEvent::NoteOn { channel, key, velocity });
        self.push(
            at_frame.saturating_add(duration_frames),
            MidiEvent::NoteOff { channel, key },
        );
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// Events in render order (frame, then insertion order).
    pub fn ordered(&self) -> Vec<ScheduledEvent> {
        let mut idx: Vec<usize> = (0..self.events.len()).collect();
        idx.sort_by_key(|&i| (self.events[i].at_frame, self.seq[i]));
        idx.into_iter().map(|i| self.events[i]).collect()
    }

    /// Last scheduled frame, or 0 for an empty score.
    pub fn end_frame(&self) -> u64 {
        self.events.iter().map(|e| e.at_frame).max().unwrap_or(0)
    }
}
