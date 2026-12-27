//! Token-bucket rate limiting (bandwidth caps for the relay and for
//! handshake attempts). Caller-driven time (`now_ms`, monotonic), like
//! the rest of tork_net, so tests are deterministic.
//!
//! A bucket refills at `bytes_per_sec`, holds at most `burst_bytes`,
//! and a packet is admitted only if the bucket can pay its full size.
//! Denied packets are dropped, never queued — queuing excess UDP game
//! traffic only adds latency to packets that are already stale.

#[derive(Debug, Clone)]
pub struct TokenBucket {
    bytes_per_sec: u64,
    burst_bytes: u64,
    tokens: f64,
    last_ms: Option<u64>,
}

impl TokenBucket {
    /// `bytes_per_sec == 0` means unlimited.
    pub fn new(bytes_per_sec: u64, burst_bytes: u64) -> Self {
        TokenBucket {
            bytes_per_sec,
            burst_bytes: burst_bytes.max(1),
            tokens: burst_bytes as f64, // start full: join bursts are normal
            last_ms: None,
        }
    }

    pub fn is_unlimited(&self) -> bool {
        self.bytes_per_sec == 0
    }

    fn refill(&mut self, now_ms: u64) {
        if let Some(last) = self.last_ms {
            if now_ms > last {
                let gained =
                    (now_ms - last) as f64 * self.bytes_per_sec as f64 / 1000.0;
                self.tokens = (self.tokens + gained).min(self.burst_bytes as f64);
            }
        }
        self.last_ms = Some(now_ms);
    }

    /// Try to spend `bytes` at `now_ms`. A single packet larger than
    /// the burst capacity is admitted only from a full bucket (and
    /// empties it), so oversize-but-legal packets are not starved
    /// forever while still being charged.
    pub fn try_consume(&mut self, bytes: usize, now_ms: u64) -> bool {
        if self.is_unlimited() {
            return true;
        }
        self.refill(now_ms);
        let cost = bytes as f64;
        if self.tokens >= cost.min(self.burst_bytes as f64) {
            self.tokens = (self.tokens - cost).max(0.0);
            true
        } else {
            false
        }
    }

    /// Tokens currently available (after refill to `now_ms`).
    pub fn available(&mut self, now_ms: u64) -> u64 {
        if self.is_unlimited() {
            return u64::MAX;
        }
        self.refill(now_ms);
        self.tokens as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn burst_then_throttle_then_refill() {
        let mut b = TokenBucket::new(1000, 1000); // 1 kB/s, 1 kB burst
        assert!(b.try_consume(600, 0));
        assert!(b.try_consume(400, 0));
        assert!(!b.try_consume(1, 0)); // empty
        assert!(!b.try_consume(500, 250)); // only 250 refilled
        assert!(b.try_consume(500, 500));
    }

    #[test]
    fn refill_caps_at_burst() {
        let mut b = TokenBucket::new(1000, 100);
        assert!(b.try_consume(100, 0));
        assert_eq!(b.available(60_000), 100);
    }

    #[test]
    fn unlimited_always_admits() {
        let mut b = TokenBucket::new(0, 1);
        assert!(b.try_consume(10_000_000, 0));
        assert!(b.try_consume(10_000_000, 0));
    }

    #[test]
    fn oversize_packet_needs_full_bucket() {
        let mut b = TokenBucket::new(1000, 100);
        assert!(b.try_consume(500, 0)); // full bucket pays, empties
        assert!(!b.try_consume(500, 0));
        assert!(b.try_consume(500, 100)); // refilled to burst cap
    }

    #[test]
    fn clock_going_backwards_does_not_mint_tokens() {
        let mut b = TokenBucket::new(1000, 100);
        assert!(b.try_consume(100, 1000));
        assert!(!b.try_consume(1, 0));
    }
}
