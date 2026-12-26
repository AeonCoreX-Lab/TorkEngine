//! Deterministic network-condition simulation for tests.
//!
//! [`LossyTransport`] wraps any [`Transport`] and, on the send path, drops,
//! duplicates and reorders packets according to a seeded PRNG — so a loss
//! test fails the same way every run, never flakily. Latency is simulated
//! separately by the caller's clock: `Connection::poll(now_ms)` takes time
//! as an argument, so a test can simply schedule polls 50 ms apart to model
//! a 100 ms round trip.

use crate::error::Result;
use crate::transport::Transport;

/// Small deterministic PRNG (xorshift64*). Not cryptographic; it only needs
/// to be reproducible from a seed.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        // Avoid the all-zero fixed point.
        Rng(seed | 1)
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Uniform in [0, 1).
    pub fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

#[derive(Debug, Clone, Copy)]
pub struct LossConfig {
    /// Probability [0,1] a sent packet is dropped.
    pub loss: f64,
    /// Probability [0,1] a sent packet is delivered twice.
    pub duplicate: f64,
    /// Hold up to this many packets and release them in random order.
    /// 0 = no reordering.
    pub reorder: usize,
    pub seed: u64,
}

impl Default for LossConfig {
    fn default() -> Self {
        LossConfig {
            loss: 0.0,
            duplicate: 0.0,
            reorder: 0,
            seed: 0x7_0AC_5EED,
        }
    }
}

pub struct LossyTransport<T: Transport> {
    inner: T,
    cfg: LossConfig,
    rng: Rng,
    held: Vec<Vec<u8>>,
    pub dropped: u64,
    pub duplicated: u64,
}

impl<T: Transport> LossyTransport<T> {
    pub fn new(inner: T, cfg: LossConfig) -> LossyTransport<T> {
        LossyTransport {
            inner,
            cfg,
            rng: Rng::new(cfg.seed),
            held: Vec::new(),
            dropped: 0,
            duplicated: 0,
        }
    }

    pub fn inner(&self) -> &T {
        &self.inner
    }

    /// Release every held (reordering) packet immediately, in random order.
    pub fn flush(&mut self) {
        while !self.held.is_empty() {
            let idx = self.rng.below(self.held.len());
            let packet = self.held.swap_remove(idx);
            let _ = self.inner.send(&packet);
        }
    }

    fn emit(&mut self, packet: Vec<u8>) {
        if self.cfg.reorder == 0 {
            let _ = self.inner.send(&packet);
            return;
        }
        self.held.push(packet);
        if self.held.len() > self.cfg.reorder {
            let idx = self.rng.below(self.held.len());
            let packet = self.held.swap_remove(idx);
            let _ = self.inner.send(&packet);
        }
    }
}

impl<T: Transport> Transport for LossyTransport<T> {
    fn send(&mut self, packet: &[u8]) -> Result<()> {
        if self.rng.next_f64() < self.cfg.loss {
            self.dropped += 1;
            return Ok(());
        }
        self.emit(packet.to_vec());
        if self.rng.next_f64() < self.cfg.duplicate {
            self.duplicated += 1;
            self.emit(packet.to_vec());
        }
        Ok(())
    }

    fn recv(&mut self) -> Option<Vec<u8>> {
        // Each poll drains recv(); releasing one held packet per recv call
        // keeps reordered traffic flowing without an explicit flush, while
        // still delivering it out of order.
        if !self.held.is_empty() {
            let idx = self.rng.below(self.held.len());
            let packet = self.held.swap_remove(idx);
            let _ = self.inner.send(&packet);
        }
        self.inner.recv()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::LoopbackTransport;

    #[test]
    fn rng_is_deterministic() {
        let mut a = Rng::new(42);
        let mut b = Rng::new(42);
        for _ in 0..100 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
    }

    #[test]
    fn total_loss_drops_everything() {
        let (a, mut b) = LoopbackTransport::pair();
        let mut lossy = LossyTransport::new(
            a,
            LossConfig {
                loss: 1.0,
                ..Default::default()
            },
        );
        for _ in 0..10 {
            lossy.send(b"x").unwrap();
        }
        assert_eq!(lossy.dropped, 10);
        assert!(b.recv().is_none());
    }

    #[test]
    fn duplication_delivers_twice() {
        let (a, mut b) = LoopbackTransport::pair();
        let mut lossy = LossyTransport::new(
            a,
            LossConfig {
                duplicate: 1.0,
                ..Default::default()
            },
        );
        lossy.send(b"x").unwrap();
        assert_eq!(b.recv().unwrap(), b"x");
        assert_eq!(b.recv().unwrap(), b"x");
        assert!(b.recv().is_none());
    }
}
