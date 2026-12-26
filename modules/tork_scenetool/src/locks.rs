//! Asset lock table: who is editing what.
//!
//! Binary assets (meshes, textures, audio) do not merge. The lock
//! table records one owner per asset so a second editor gets a
//! clear conflict instead of silently overwriting work. Locks may
//! carry a TTL on a caller-supplied logical clock (seconds): an
//! expired lock can be taken over, so a crashed editor does not
//! lock an asset forever. No wall clock is read here.

use std::collections::BTreeMap;
use std::fmt;

/// One held lock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lock {
    pub asset: String,
    pub owner: String,
    /// Logical time the lock was taken.
    pub acquired_at: u64,
    /// Logical expiry time; `None` = held until released.
    pub expires_at: Option<u64>,
}

impl Lock {
    pub fn is_expired(&self, now: u64) -> bool {
        self.expires_at.map_or(false, |expiry| now >= expiry)
    }
}

/// Why a lock operation was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockError {
    /// Asset is locked by someone else (and not expired).
    Conflict { asset: String, holder: String },
    /// Release attempted by a non-owner, or asset not locked.
    NotHeld { asset: String },
}

impl fmt::Display for LockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LockError::Conflict { asset, holder } => {
                write!(f, "asset '{asset}' is locked by {holder}")
            }
            LockError::NotHeld { asset } => {
                write!(f, "asset '{asset}' is not locked by you")
            }
        }
    }
}

impl std::error::Error for LockError {}

/// Asset -> lock table. Iteration is sorted by asset path.
#[derive(Debug, Clone, Default)]
pub struct AssetLockTable {
    locks: BTreeMap<String, Lock>,
}

impl AssetLockTable {
    pub fn new() -> AssetLockTable {
        AssetLockTable::default()
    }

    /// Acquire `asset` for `owner` at logical time `now`, with an
    /// optional TTL in seconds. Re-acquiring your own lock refreshes
    /// it. Taking over an expired lock succeeds and reports the
    /// previous holder via the returned `Option` (so the UI can
    /// warn "took over from X").
    pub fn acquire(
        &mut self,
        asset: &str,
        owner: &str,
        now: u64,
        ttl_seconds: Option<u64>,
    ) -> Result<Option<String>, LockError> {
        let mut took_over_from = None;
        if let Some(existing) = self.locks.get(asset) {
            if existing.owner != owner {
                if existing.is_expired(now) {
                    took_over_from = Some(existing.owner.clone());
                } else {
                    return Err(LockError::Conflict {
                        asset: asset.to_string(),
                        holder: existing.owner.clone(),
                    });
                }
            }
        }
        self.locks.insert(
            asset.to_string(),
            Lock {
                asset: asset.to_string(),
                owner: owner.to_string(),
                acquired_at: now,
                expires_at: ttl_seconds.map(|ttl| now.saturating_add(ttl)),
            },
        );
        Ok(took_over_from)
    }

    /// Release `asset`; only the owner may. Releasing an expired
    /// lock you own still works (it is yours until taken).
    pub fn release(&mut self, asset: &str, owner: &str) -> Result<(), LockError> {
        match self.locks.get(asset) {
            Some(lock) if lock.owner == owner => {
                self.locks.remove(asset);
                Ok(())
            }
            _ => Err(LockError::NotHeld {
                asset: asset.to_string(),
            }),
        }
    }

    /// Force-release regardless of owner (admin action). Returns
    /// the previous holder if there was one. Deliberately separate
    /// from `release` so call sites read as the override they are.
    pub fn force_release(&mut self, asset: &str) -> Option<String> {
        self.locks.remove(asset).map(|lock| lock.owner)
    }

    /// Current lock on `asset`, if any (expired or not — check
    /// [`Lock::is_expired`]).
    pub fn lock_for(&self, asset: &str) -> Option<&Lock> {
        self.locks.get(asset)
    }

    /// Who holds `asset` at time `now`; expired locks hold nobody.
    pub fn holder(&self, asset: &str, now: u64) -> Option<&str> {
        self.locks
            .get(asset)
            .filter(|lock| !lock.is_expired(now))
            .map(|lock| lock.owner.as_str())
    }

    /// All locks, sorted by asset.
    pub fn locks(&self) -> Vec<&Lock> {
        self.locks.values().collect()
    }

    /// Locks held by one owner, sorted by asset.
    pub fn locks_of(&self, owner: &str) -> Vec<&Lock> {
        self.locks
            .values()
            .filter(|lock| lock.owner == owner)
            .collect()
    }

    /// Drop expired locks; returns how many were dropped.
    pub fn prune_expired(&mut self, now: u64) -> usize {
        let before = self.locks.len();
        self.locks.retain(|_, lock| !lock.is_expired(now));
        before - self.locks.len()
    }

    pub fn len(&self) -> usize {
        self.locks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.locks.is_empty()
    }
}
