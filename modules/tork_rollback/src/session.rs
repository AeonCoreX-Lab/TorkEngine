//! Rollback session driver: input delay, remote-input prediction,
//! and rollback + resimulation when a confirmed remote input
//! differs from what was predicted.
//!
//! Frame model: `current_frame` is the next frame to simulate.
//! Before simulating frame f we snapshot the state *at the start
//! of f*, so rolling back to f restores that snapshot and
//! resimulates f..current. Local inputs are delayed by
//! `input_delay` frames (scheduled into the future); remote inputs
//! are predicted as "repeat last confirmed" until confirmed.

use crate::ring::{RingError, SnapshotRing};
use crate::DeterministicSim;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug)]
pub struct SessionConfig {
    pub player_count: usize,
    pub local_player: usize,
    /// Frames of local input delay (0..=8 typical).
    pub input_delay: u64,
    /// Snapshot ring capacity = max rollback window in frames.
    pub rollback_window: usize,
}

impl Default for SessionConfig {
    fn default() -> Self {
        SessionConfig {
            player_count: 2,
            local_player: 0,
            input_delay: 2,
            rollback_window: 128,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RollbackStats {
    pub rollbacks: u64,
    pub resimulated_frames: u64,
    pub max_rollback_depth: u64,
    pub predictions_confirmed_correct: u64,
    pub predictions_wrong: u64,
}

pub struct Session<S: DeterministicSim> {
    sim: S,
    cfg: SessionConfig,
    ring: SnapshotRing,
    current_frame: u64,
    /// Confirmed inputs: frame -> per-player Option (None = not yet
    /// confirmed for remote players; local always confirmed once
    /// scheduled).
    confirmed: BTreeMap<u64, Vec<Option<S::Input>>>,
    /// Inputs actually used per simulated frame (for comparison
    /// when confirmations arrive).
    used: BTreeMap<u64, Vec<S::Input>>,
    /// Last confirmed input per player, for prediction.
    last_confirmed: Vec<Option<S::Input>>,
    default_input: S::Input,
    pub stats: RollbackStats,
}

impl<S: DeterministicSim> Session<S> {
    pub fn new(sim: S, cfg: SessionConfig, default_input: S::Input) -> Self {
        assert!(cfg.player_count >= 1);
        assert!(cfg.local_player < cfg.player_count);
        let mut session = Session {
            sim,
            ring: SnapshotRing::new(cfg.rollback_window),
            cfg,
            current_frame: 0,
            confirmed: BTreeMap::new(),
            used: BTreeMap::new(),
            last_confirmed: vec![None; cfg.player_count],
            default_input: default_input.clone(),
            stats: RollbackStats::default(),
        };
        // Frames inside the input-delay window use the default
        // local input, confirmed from the start.
        for frame in 0..cfg.input_delay {
            let local = cfg.local_player;
            session.confirmed_slot(frame)[local] = Some(default_input.clone());
        }
        session
    }

    pub fn sim(&self) -> &S {
        &self.sim
    }
    pub fn current_frame(&self) -> u64 {
        self.current_frame
    }
    /// Highest frame where every player's input is confirmed.
    pub fn confirmed_frame(&self) -> Option<u64> {
        let mut last = None;
        for frame in 0..self.current_frame {
            match self.confirmed.get(&frame) {
                Some(inputs) if inputs.iter().all(|i| i.is_some()) => last = Some(frame),
                _ => break,
            }
        }
        last
    }

    fn confirmed_slot(&mut self, frame: u64) -> &mut Vec<Option<S::Input>> {
        let n = self.cfg.player_count;
        self.confirmed
            .entry(frame)
            .or_insert_with(|| vec![None; n])
    }

    /// Inputs to simulate `frame` with: confirmed where available,
    /// predicted (repeat last confirmed, else default) elsewhere.
    fn inputs_for(&self, frame: u64) -> Vec<S::Input> {
        (0..self.cfg.player_count)
            .map(|p| {
                if let Some(slot) = self.confirmed.get(&frame) {
                    if let Some(input) = &slot[p] {
                        return input.clone();
                    }
                }
                // Predict from the latest confirmed input at or
                // before this frame for that player.
                for f in (0..=frame).rev() {
                    if let Some(slot) = self.confirmed.get(&f) {
                        if let Some(input) = &slot[p] {
                            return input.clone();
                        }
                    }
                }
                self.default_input.clone()
            })
            .collect()
    }

    /// Simulate one frame using the given local input (subject to
    /// input delay). Returns the frame that was simulated.
    pub fn advance(&mut self, local_input: S::Input) -> u64 {
        let scheduled = self.current_frame + self.cfg.input_delay;
        let local = self.cfg.local_player;
        self.confirmed_slot(scheduled)[local] = Some(local_input);
        let frame = self.current_frame;
        self.simulate_frame(frame);
        self.current_frame += 1;
        frame
    }

    fn simulate_frame(&mut self, frame: u64) {
        // Snapshot state at start of frame for potential rollback.
        let blob = self.sim.save();
        self.ring.save(frame, blob);
        let inputs = self.inputs_for(frame);
        self.used.insert(frame, inputs.clone());
        self.sim.advance(&inputs);
        // Prune history older than the rollback window.
        if frame > self.cfg.rollback_window as u64 {
            let cutoff = frame - self.cfg.rollback_window as u64;
            self.used.retain(|f, _| *f >= cutoff);
            self.confirmed.retain(|f, _| *f >= cutoff || *f >= self.current_frame);
        }
    }

    /// Deliver a confirmed remote input. If it contradicts the
    /// prediction used for an already-simulated frame, roll back
    /// to that frame and resimulate to the present. Returns the
    /// rollback depth (0 = prediction was right / future frame).
    pub fn add_remote_input(
        &mut self,
        player: usize,
        frame: u64,
        input: S::Input,
    ) -> Result<u64, RingError> {
        assert!(player < self.cfg.player_count);
        assert_ne!(player, self.cfg.local_player, "remote input for local player");
        self.confirmed_slot(frame)[player] = Some(input.clone());
        if self.last_confirmed[player].is_none()
            || frame >= self.current_frame.saturating_sub(1)
        {
            self.last_confirmed[player] = Some(input.clone());
        }
        if frame >= self.current_frame {
            return Ok(0); // not simulated yet
        }
        let predicted = self
            .used
            .get(&frame)
            .map(|inputs| inputs[player].clone());
        match predicted {
            Some(p) if p == input => {
                self.stats.predictions_confirmed_correct += 1;
                Ok(0)
            }
            Some(_) => {
                self.stats.predictions_wrong += 1;
                self.rollback_to(frame)
            }
            None => Ok(0),
        }
    }

    fn rollback_to(&mut self, frame: u64) -> Result<u64, RingError> {
        let blob = self.ring.load(frame)?.to_vec();
        self.sim.load(&blob);
        let depth = self.current_frame - frame;
        for f in frame..self.current_frame {
            self.simulate_frame(f);
        }
        self.stats.rollbacks += 1;
        self.stats.resimulated_frames += depth;
        self.stats.max_rollback_depth = self.stats.max_rollback_depth.max(depth);
        Ok(depth)
    }

    /// Checksum of the current (possibly predicted) state.
    pub fn current_checksum(&self) -> crate::Checksum {
        self.sim.checksum()
    }

    /// Snapshot checksum recorded at the start of `frame`, if the
    /// frame is still inside the rollback window.
    pub fn frame_checksum(&self, frame: u64) -> Option<crate::Checksum> {
        self.ring.checksum_of(frame)
    }
}
