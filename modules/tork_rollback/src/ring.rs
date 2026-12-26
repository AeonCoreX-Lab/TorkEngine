//! Frame-indexed snapshot ring buffer: opaque state blobs with
//! checksums, bounded capacity, explicit error when a frame has
//! already been evicted (rollback window exceeded).

use crate::checksum::{checksum_bytes, Checksum};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RingError {
    /// Frame is older than the oldest retained snapshot.
    Evicted { frame: u64, oldest: u64 },
    /// Frame was never saved (future frame or gap).
    Missing { frame: u64 },
    /// Stored blob does not match its recorded checksum.
    Corrupt { frame: u64 },
}

#[derive(Clone, Debug)]
struct Slot {
    frame: u64,
    blob: Vec<u8>,
    checksum: Checksum,
}

#[derive(Clone, Debug)]
pub struct SnapshotRing {
    slots: Vec<Option<Slot>>,
    capacity: usize,
    newest: Option<u64>,
}

impl SnapshotRing {
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        SnapshotRing {
            slots: (0..capacity).map(|_| None).collect(),
            capacity,
            newest: None,
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn newest_frame(&self) -> Option<u64> {
        self.newest
    }

    pub fn oldest_frame(&self) -> Option<u64> {
        self.slots
            .iter()
            .flatten()
            .map(|s| s.frame)
            .min()
    }

    /// Save (or overwrite, during resimulation) the snapshot for
    /// `frame`. Returns the blob checksum.
    pub fn save(&mut self, frame: u64, blob: Vec<u8>) -> Checksum {
        let checksum = checksum_bytes(&blob);
        let idx = (frame as usize) % self.capacity;
        self.slots[idx] = Some(Slot {
            frame,
            blob,
            checksum,
        });
        self.newest = Some(match self.newest {
            Some(n) => n.max(frame),
            None => frame,
        });
        checksum
    }

    /// Load the blob for `frame`, verifying its checksum.
    pub fn load(&self, frame: u64) -> Result<&[u8], RingError> {
        let idx = (frame as usize) % self.capacity;
        match &self.slots[idx] {
            Some(slot) if slot.frame == frame => {
                if checksum_bytes(&slot.blob) != slot.checksum {
                    Err(RingError::Corrupt { frame })
                } else {
                    Ok(&slot.blob)
                }
            }
            _ => match self.oldest_frame() {
                Some(oldest) if frame < oldest => Err(RingError::Evicted { frame, oldest }),
                _ => Err(RingError::Missing { frame }),
            },
        }
    }

    pub fn checksum_of(&self, frame: u64) -> Option<Checksum> {
        let idx = (frame as usize) % self.capacity;
        match &self.slots[idx] {
            Some(slot) if slot.frame == frame => Some(slot.checksum),
            _ => None,
        }
    }

    pub fn contains(&self, frame: u64) -> bool {
        self.checksum_of(frame).is_some()
    }
}
