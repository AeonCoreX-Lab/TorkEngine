//! Replay recording and playback with divergence detection.
//! A replay is the initial state blob plus, per frame, every
//! player's input and the checksum of the state *after* that
//! frame. Playback re-simulates and reports the first frame whose
//! checksum differs — that is where determinism broke (or the
//! replay was tampered with / recorded on another build).

use crate::{Checksum, DeterministicSim};

#[derive(Clone, Debug)]
pub struct Replay<I> {
    pub initial_state: Vec<u8>,
    pub player_count: usize,
    /// (inputs per player, checksum after frame) per frame.
    pub frames: Vec<(Vec<I>, Checksum)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Divergence {
    pub frame: u64,
    pub expected: Checksum,
    pub actual: Checksum,
}

/// Wraps a sim, recording inputs + checksums as it advances.
pub struct ReplayRecorder<S: DeterministicSim> {
    sim: S,
    replay: Replay<S::Input>,
}

impl<S: DeterministicSim> ReplayRecorder<S> {
    pub fn new(sim: S, player_count: usize) -> Self {
        let initial_state = sim.save();
        ReplayRecorder {
            sim,
            replay: Replay {
                initial_state,
                player_count,
                frames: Vec::new(),
            },
        }
    }

    pub fn advance(&mut self, inputs: &[S::Input]) {
        assert_eq!(inputs.len(), self.replay.player_count);
        self.sim.advance(inputs);
        let checksum = self.sim.checksum();
        self.replay.frames.push((inputs.to_vec(), checksum));
    }

    pub fn sim(&self) -> &S {
        &self.sim
    }

    pub fn finish(self) -> Replay<S::Input> {
        self.replay
    }
}

impl<I: Clone> Replay<I> {
    pub fn frame_count(&self) -> u64 {
        self.frames.len() as u64
    }

    /// Play back on a fresh sim instance. Ok(final checksum) if
    /// every frame matches, Err(first divergence) otherwise.
    pub fn verify<S: DeterministicSim<Input = I>>(
        &self,
        sim: &mut S,
    ) -> Result<Checksum, Divergence> {
        sim.load(&self.initial_state);
        let mut last = sim.checksum();
        for (frame, (inputs, expected)) in self.frames.iter().enumerate() {
            sim.advance(inputs);
            last = sim.checksum();
            if last != *expected {
                return Err(Divergence {
                    frame: frame as u64,
                    expected: *expected,
                    actual: last,
                });
            }
        }
        Ok(last)
    }
}
