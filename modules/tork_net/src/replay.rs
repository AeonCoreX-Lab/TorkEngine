//! Sliding-window replay protection for session packet counters.
//!
//! Modelled on WireGuard's transport-data replay filter (Donenfeld,
//! "WireGuard: Next Generation Kernel Network Tunnel", NDSS 2017 /
//! 2020 revision, §5.4): the sender's monotonically increasing 64-bit
//! counter doubles as the AEAD nonce, and the receiver keeps the
//! greatest counter seen plus a bitmap of the previous
//! [`WINDOW_BITS`] counters, so out-of-order UDP delivery is accepted
//! while duplicates and packets older than the window are dropped.
//!
//! Crucially, callers must verify the AEAD tag *before* calling
//! [`ReplayWindow::check_and_mark`], so unauthenticated packets can
//! never poison the window (WireGuard paper, same section).

/// Width of the replay window in packets (WireGuard uses ~2048).
pub const WINDOW_BITS: u64 = 2048;
const WORDS: usize = (WINDOW_BITS / 64) as usize;

#[derive(Debug, Clone)]
pub struct ReplayWindow {
    /// Greatest counter accepted so far; `None` before the first packet.
    highest: Option<u64>,
    /// Bit `i` set means counter `highest - i` has been accepted.
    bits: [u64; WORDS],
}

impl Default for ReplayWindow {
    fn default() -> Self {
        Self::new()
    }
}

impl ReplayWindow {
    pub fn new() -> Self {
        ReplayWindow {
            highest: None,
            bits: [0; WORDS],
        }
    }

    pub fn highest(&self) -> Option<u64> {
        self.highest
    }

    /// Returns `true` and marks `counter` as seen if it is fresh;
    /// `false` if it is a duplicate or older than the window.
    /// Call only after AEAD verification succeeds.
    pub fn check_and_mark(&mut self, counter: u64) -> bool {
        let highest = match self.highest {
            None => {
                self.highest = Some(counter);
                self.bits = [0; WORDS];
                self.bits[0] = 1;
                return true;
            }
            Some(h) => h,
        };
        if counter > highest {
            let shift = counter - highest;
            if shift >= WINDOW_BITS {
                self.bits = [0; WORDS];
            } else {
                self.shift_left(shift as usize);
            }
            self.highest = Some(counter);
            self.bits[0] |= 1;
            true
        } else {
            let age = highest - counter;
            if age >= WINDOW_BITS {
                return false; // too old
            }
            let word = (age / 64) as usize;
            let bit = 1u64 << (age % 64);
            if self.bits[word] & bit != 0 {
                false // duplicate / replay
            } else {
                self.bits[word] |= bit;
                true
            }
        }
    }

    /// Move every recorded counter `shift` positions older.
    fn shift_left(&mut self, shift: usize) {
        let word_shift = shift / 64;
        let bit_shift = shift % 64;
        let mut out = [0u64; WORDS];
        for i in (0..WORDS).rev() {
            if i < word_shift {
                continue;
            }
            let mut v = self.bits[i - word_shift] << bit_shift;
            if bit_shift != 0 && i > word_shift {
                v |= self.bits[i - word_shift - 1] >> (64 - bit_shift);
            }
            out[i] = v;
        }
        self.bits = out;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_in_order_and_rejects_duplicates() {
        let mut w = ReplayWindow::new();
        for c in 0..100 {
            assert!(w.check_and_mark(c), "counter {c}");
        }
        for c in 0..100 {
            assert!(!w.check_and_mark(c), "replay {c}");
        }
    }

    #[test]
    fn accepts_out_of_order_within_window() {
        let mut w = ReplayWindow::new();
        assert!(w.check_and_mark(10));
        assert!(w.check_and_mark(12));
        assert!(w.check_and_mark(11)); // gap filled late
        assert!(!w.check_and_mark(11));
        assert!(w.check_and_mark(0));
    }

    #[test]
    fn rejects_older_than_window() {
        let mut w = ReplayWindow::new();
        assert!(w.check_and_mark(0));
        assert!(w.check_and_mark(WINDOW_BITS)); // window now (0, 2048]
        assert!(!w.check_and_mark(0)); // exactly WINDOW_BITS old
        assert!(w.check_and_mark(1));
        assert!(!w.check_and_mark(1));
    }

    #[test]
    fn large_jump_resets_window() {
        let mut w = ReplayWindow::new();
        assert!(w.check_and_mark(5));
        assert!(w.check_and_mark(1_000_000));
        assert!(!w.check_and_mark(5));
        assert!(w.check_and_mark(999_999));
        assert!(!w.check_and_mark(1_000_000));
    }

    #[test]
    fn first_packet_may_start_anywhere() {
        let mut w = ReplayWindow::new();
        assert!(w.check_and_mark(u64::MAX - 10));
        assert!(!w.check_and_mark(u64::MAX - 10));
        assert!(w.check_and_mark(u64::MAX - 11));
    }
}
