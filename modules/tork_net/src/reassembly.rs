//! Fragment reassembly.
//!
//! A message larger than one packet's payload is split by the sender into
//! numbered fragments; the receiver collects them here keyed by
//! `(reliable, msg_id)` until every fragment has arrived, then hands back
//! the joined message exactly once.
//!
//! Bounds (a peer must not be able to exhaust memory):
//! - at most `max_partials` incomplete messages are tracked; beyond that,
//!   new fragments are [`Outcome::Rejected`] — for the reliable channel the
//!   connection then withholds the ack, so the sender retransmits later
//!   instead of the data being silently lost;
//! - a message whose declared fragments would exceed `max_message_bytes`
//!   is rejected;
//! - inconsistent fragment counts for one `msg_id` drop the partial.
//!
//! Expiry: unreliable partials expire after a timeout (a lost fragment
//! means the message is gone for good). Reliable partials never expire —
//! their received fragments were acked and will not be resent, so expiring
//! them would wedge the ordered stream permanently. They are bounded by
//! `max_partials` / `max_message_bytes` instead.

use std::collections::HashMap;

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Message complete; here are its bytes.
    Complete(Vec<u8>),
    /// Fragment stored, message still incomplete.
    Stored,
    /// Fragment (or whole message) already known; nothing changed.
    Duplicate,
    /// Refused (limits / inconsistency). Caller must not ack reliable data.
    Rejected,
}

struct Partial {
    frag_count: u16,
    parts: Vec<Option<Vec<u8>>>,
    received: usize,
    bytes: usize,
    last_seen_ms: u64,
}

pub struct Reassembler {
    partials: HashMap<(bool, u32), Partial>,
    max_partials: usize,
    max_message_bytes: usize,
    unreliable_timeout_ms: u64,
}

impl Reassembler {
    pub fn new(
        max_partials: usize,
        max_message_bytes: usize,
        unreliable_timeout_ms: u64,
    ) -> Reassembler {
        Reassembler {
            partials: HashMap::new(),
            max_partials,
            max_message_bytes,
            unreliable_timeout_ms,
        }
    }

    pub fn partial_count(&self) -> usize {
        self.partials.len()
    }

    pub fn add(
        &mut self,
        reliable: bool,
        msg_id: u32,
        frag_index: u16,
        frag_count: u16,
        payload: Vec<u8>,
        now_ms: u64,
    ) -> Outcome {
        if payload.len() > self.max_message_bytes {
            return Outcome::Rejected;
        }
        let key = (reliable, msg_id);
        if !self.partials.contains_key(&key) {
            if self.partials.len() >= self.max_partials {
                return Outcome::Rejected;
            }
            // A single-fragment message needs no bookkeeping at all.
            if frag_count == 1 {
                return Outcome::Complete(payload);
            }
            self.partials.insert(
                key,
                Partial {
                    frag_count,
                    parts: (0..frag_count).map(|_| None).collect(),
                    received: 0,
                    bytes: 0,
                    last_seen_ms: now_ms,
                },
            );
        }
        let partial = self.partials.get_mut(&key).unwrap();
        if partial.frag_count != frag_count {
            self.partials.remove(&key);
            return Outcome::Rejected;
        }
        let slot = &mut partial.parts[frag_index as usize];
        if slot.is_some() {
            partial.last_seen_ms = now_ms;
            return Outcome::Duplicate;
        }
        if partial.bytes + payload.len() > self.max_message_bytes {
            self.partials.remove(&key);
            return Outcome::Rejected;
        }
        partial.bytes += payload.len();
        *slot = Some(payload);
        partial.received += 1;
        partial.last_seen_ms = now_ms;
        if partial.received < partial.frag_count as usize {
            return Outcome::Stored;
        }
        let partial = self.partials.remove(&key).unwrap();
        let mut out = Vec::with_capacity(partial.bytes);
        for part in partial.parts {
            out.extend_from_slice(&part.unwrap());
        }
        Outcome::Complete(out)
    }

    /// Drop stale unreliable partials. Returns how many were dropped.
    pub fn expire(&mut self, now_ms: u64) -> usize {
        let timeout = self.unreliable_timeout_ms;
        let before = self.partials.len();
        self.partials.retain(|(reliable, _), p| {
            *reliable || now_ms.saturating_sub(p.last_seen_ms) < timeout
        });
        before - self.partials.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r() -> Reassembler {
        Reassembler::new(4, 1024, 1000)
    }

    #[test]
    fn single_fragment_completes_immediately() {
        let mut r = r();
        assert_eq!(
            r.add(true, 0, 0, 1, b"hi".to_vec(), 0),
            Outcome::Complete(b"hi".to_vec())
        );
        assert_eq!(r.partial_count(), 0);
    }

    #[test]
    fn out_of_order_fragments_join() {
        let mut r = r();
        assert_eq!(r.add(true, 7, 2, 3, b"c".to_vec(), 0), Outcome::Stored);
        assert_eq!(r.add(true, 7, 0, 3, b"a".to_vec(), 0), Outcome::Stored);
        assert_eq!(
            r.add(true, 7, 2, 3, b"c".to_vec(), 0),
            Outcome::Duplicate
        );
        assert_eq!(
            r.add(true, 7, 1, 3, b"b".to_vec(), 0),
            Outcome::Complete(b"abc".to_vec())
        );
    }

    #[test]
    fn limits_and_expiry() {
        let mut r = Reassembler::new(1, 8, 1000);
        assert_eq!(r.add(false, 0, 0, 2, b"1234".to_vec(), 0), Outcome::Stored);
        // Second partial would exceed max_partials.
        assert_eq!(r.add(false, 1, 0, 2, b"x".to_vec(), 0), Outcome::Rejected);
        // Unreliable partial expires; reliable one does not.
        assert_eq!(r.expire(2000), 1);
        assert_eq!(r.add(true, 0, 0, 2, b"1234".to_vec(), 0), Outcome::Stored);
        assert_eq!(r.expire(999_999), 0);
        // Oversize message rejected.
        let mut r2 = Reassembler::new(4, 4, 1000);
        assert_eq!(r2.add(true, 0, 0, 2, b"12345".to_vec(), 0), Outcome::Rejected);
    }
}
