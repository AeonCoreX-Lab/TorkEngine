//! Session driver: ties state, save/load, delta replication,
//! interest filtering and the rollback ring into the per-tick
//! calls a game loop makes, plus the transport wiring trait.
//!
//! Wiring to tork_net (no dependency — bytes are opaque):
//! implement [`Transport`] over a `tork_net::Connection`
//! (`send_reliable` / `send_unreliable`), then:
//! - server, on client join: `transport.send_reliable(&session.full_snapshot_bytes())`
//! - server, per tick per client: `transport.send_unreliable(&session.delta_bytes_for(&mut client_interest, center))`
//!   (or reliable, if you prefer never resyncing)
//! - client, on message: `session.apply_remote(&bytes)` — on
//!   [`ReplicationError::StaleBase`], ask the server for a full
//!   snapshot.
//! - save game: `session.save_bytes()` to disk; load with
//!   [`Session::load_bytes`].

use crate::interest::InterestSet;
use crate::replication::{
    apply_delta, decode_delta, encode_delta, full_snapshot, interest_delta, take_delta,
    ReplicationError,
};
use crate::rollback::{ResimRequest, RingError, RollbackHook, SnapshotRing};
use crate::save::{decode_save, encode_save, SaveError};
use crate::state::SessionState;

/// Minimal transport the game adapts to tork_net (or any other
/// channel). Errors are the adapter's own type.
pub trait Transport {
    type Error;
    fn send_reliable(&mut self, bytes: &[u8]) -> Result<(), Self::Error>;
    fn send_unreliable(&mut self, bytes: &[u8]) -> Result<(), Self::Error>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Server,
    Client,
}

#[derive(Clone, Debug)]
pub struct Session {
    pub role: Role,
    pub state: SessionState,
    pub ring: SnapshotRing,
    /// Tick of the last delta taken from this state; the base
    /// tick stamped into the next one.
    last_delta_tick: u64,
}

impl Session {
    pub fn new(role: Role, rollback_capacity: usize) -> Self {
        Self {
            role,
            state: SessionState::new(),
            ring: SnapshotRing::new(rollback_capacity),
            last_delta_tick: 0,
        }
    }

    /// Advance the tick and record a rollback snapshot of the
    /// state as it stands. Call once per simulation tick, after
    /// the game has applied that tick's updates.
    pub fn advance_tick(&mut self) -> u32 {
        self.state.tick += 1;
        self.ring.record(&self.state)
    }

    /// Record a rollback snapshot at the current tick without
    /// advancing (e.g. tick 0 at session start).
    pub fn record_snapshot(&mut self) -> u32 {
        self.ring.record(&self.state)
    }

    /// Roll back to a recorded tick. Returns the resimulation
    /// request (restored tick → tick we rolled back from) for
    /// the game's rollback driver / tork_rollback session.
    pub fn rollback_to(&mut self, tick: u64) -> Result<ResimRequest, RingError> {
        let present = self.state.tick;
        self.state = self.ring.restore(tick)?;
        self.last_delta_tick = tick;
        Ok(ResimRequest {
            from_tick: tick,
            to_tick: present,
        })
    }

    /// Same as [`Session::rollback_to`], notifying a hook.
    pub fn rollback_to_with_hook(
        &mut self,
        tick: u64,
        hook: &mut impl RollbackHook,
    ) -> Result<ResimRequest, RingError> {
        let request = self.rollback_to(tick)?;
        hook.on_restore(request);
        Ok(request)
    }

    // ---- save / load ----

    pub fn save_bytes(&self) -> Vec<u8> {
        encode_save(&self.state)
    }

    /// Replace the state from save bytes. The rollback ring is
    /// reset to just the loaded tick: pre-load history belongs
    /// to a different timeline.
    pub fn load_bytes(&mut self, bytes: &[u8]) -> Result<(), SaveError> {
        self.state = decode_save(bytes)?;
        self.last_delta_tick = self.state.tick;
        let capacity = self.ring.capacity();
        self.ring = SnapshotRing::new(capacity);
        self.ring.record(&self.state);
        Ok(())
    }

    // ---- replication ----

    /// Full snapshot bytes for a joining/resyncing client.
    pub fn full_snapshot_bytes(&self) -> Vec<u8> {
        encode_delta(&full_snapshot(&self.state))
    }

    /// Delta bytes of everything dirty since the last delta
    /// taken from this session (single-client / broadcast use;
    /// clears dirty flags).
    pub fn take_delta_bytes(&mut self) -> Vec<u8> {
        let delta = take_delta(&mut self.state, self.last_delta_tick);
        self.last_delta_tick = delta.tick;
        encode_delta(&delta)
    }

    /// Interest-filtered delta bytes for one client. Dirty flags
    /// are shared across clients and are NOT cleared here; call
    /// [`Session::end_tick_replication`] after building every
    /// client's delta for the tick.
    pub fn delta_bytes_for(&self, interest: &mut InterestSet, center: [f32; 3]) -> Vec<u8> {
        encode_delta(&interest_delta(
            &self.state,
            interest,
            center,
            self.last_delta_tick,
        ))
    }

    /// Close out a tick's replication: clear dirty flags and
    /// advance the base tick stamped into future deltas.
    pub fn end_tick_replication(&mut self) {
        self.state.clear_dirty();
        self.last_delta_tick = self.state.tick;
    }

    pub fn last_delta_tick(&self) -> u64 {
        self.last_delta_tick
    }

    /// Client side: decode and apply one replication message.
    pub fn apply_remote(&mut self, bytes: &[u8]) -> Result<(), ReplicationError> {
        let delta = decode_delta(bytes)?;
        apply_delta(&mut self.state, &delta)?;
        self.last_delta_tick = self.state.tick;
        Ok(())
    }
}
