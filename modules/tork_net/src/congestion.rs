//! Basic congestion control and RTT estimation.
//!
//! The congestion window (`cwnd`, in packets) is a deliberately simple
//! TCP-style AIMD controller:
//! - **Slow start**: while `cwnd < ssthresh`, each acked packet grows the
//!   window by 1 (exponential growth per round trip).
//! - **Congestion avoidance**: above `ssthresh`, each acked packet grows
//!   the window by `1/cwnd` (about +1 packet per round trip).
//! - **Fast retransmit** (loss inferred from duplicate acks): `ssthresh`
//!   and `cwnd` are halved.
//! - **Timeout**: `ssthresh` is halved and `cwnd` collapses to 1 packet,
//!   the conservative response when the path may have changed entirely.
//!
//! This is a starting point, not a tuned internet congestion controller:
//! no pacing, no bandwidth estimation, no ECN. It exists so a burst of
//! reliable traffic cannot dump unbounded packets into a slow link and so
//! loss visibly backs the sender off.
//!
//! RTT estimation is Jacobson/Karels (as in TCP): `SRTT` and `RTTVAR`
//! exponential averages, `RTO = SRTT + 4*RTTVAR`, clamped, with exponential
//! backoff on repeated timeouts. Samples from retransmitted packets are
//! ignored (Karn's algorithm) because their ack is ambiguous.

#[derive(Debug, Clone)]
pub struct CongestionWindow {
    cwnd: f64,
    ssthresh: f64,
    max_cwnd: f64,
}

impl CongestionWindow {
    pub fn new(initial_cwnd: f64, max_cwnd: f64) -> CongestionWindow {
        CongestionWindow {
            cwnd: initial_cwnd.max(1.0),
            ssthresh: max_cwnd.max(2.0),
            max_cwnd: max_cwnd.max(1.0),
        }
    }

    /// How many unacked reliable packets may be in flight right now.
    pub fn window(&self) -> usize {
        (self.cwnd as usize).max(1)
    }

    pub fn cwnd(&self) -> f64 {
        self.cwnd
    }

    pub fn ssthresh(&self) -> f64 {
        self.ssthresh
    }

    /// `acked` packets were newly acknowledged.
    pub fn on_ack(&mut self, acked: usize) {
        for _ in 0..acked {
            if self.cwnd < self.ssthresh {
                self.cwnd += 1.0; // slow start
            } else {
                self.cwnd += 1.0 / self.cwnd; // congestion avoidance
            }
            if self.cwnd > self.max_cwnd {
                self.cwnd = self.max_cwnd;
                break;
            }
        }
    }

    /// Loss inferred from duplicate acks (the path still delivers).
    pub fn on_fast_retransmit(&mut self) {
        self.ssthresh = (self.cwnd / 2.0).max(2.0);
        self.cwnd = self.ssthresh.max(1.0);
    }

    /// Loss inferred from a retransmission timeout (the path may be gone).
    pub fn on_timeout(&mut self) {
        self.ssthresh = (self.cwnd / 2.0).max(2.0);
        self.cwnd = 1.0;
    }
}

#[derive(Debug, Clone)]
pub struct RttEstimator {
    srtt_ms: Option<f64>,
    rttvar_ms: f64,
    backoff: f64,
    initial_rto_ms: f64,
    min_rto_ms: f64,
    max_rto_ms: f64,
}

impl RttEstimator {
    pub fn new(initial_rto_ms: u64, min_rto_ms: u64, max_rto_ms: u64) -> RttEstimator {
        RttEstimator {
            srtt_ms: None,
            rttvar_ms: 0.0,
            backoff: 1.0,
            initial_rto_ms: initial_rto_ms as f64,
            min_rto_ms: min_rto_ms as f64,
            max_rto_ms: max_rto_ms as f64,
        }
    }

    /// Feed one unambiguous round-trip sample (never from a retransmission).
    pub fn sample(&mut self, rtt_ms: f64) {
        let rtt = rtt_ms.max(1.0);
        match self.srtt_ms {
            None => {
                self.srtt_ms = Some(rtt);
                self.rttvar_ms = rtt / 2.0;
            }
            Some(srtt) => {
                let err = (srtt - rtt).abs();
                self.rttvar_ms = 0.75 * self.rttvar_ms + 0.25 * err;
                self.srtt_ms = Some(0.875 * srtt + 0.125 * rtt);
            }
        }
        self.backoff = 1.0;
    }

    /// A retransmission timer fired: double the RTO until progress resumes.
    pub fn on_timeout(&mut self) {
        self.backoff = (self.backoff * 2.0).min(64.0);
    }

    /// An ack newly acknowledged data: the path is delivering, so the
    /// timeout backoff no longer applies (samples also clear it).
    pub fn on_progress(&mut self) {
        self.backoff = 1.0;
    }

    pub fn srtt_ms(&self) -> Option<f64> {
        self.srtt_ms
    }

    pub fn rto_ms(&self) -> u64 {
        let base = match self.srtt_ms {
            Some(srtt) => srtt + 4.0 * self.rttvar_ms,
            None => self.initial_rto_ms,
        };
        (base * self.backoff).clamp(self.min_rto_ms, self.max_rto_ms) as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_start_grows_fast_then_aimd() {
        let mut c = CongestionWindow::new(4.0, 1024.0);
        c.on_ack(4); // one full window acked in slow start
        assert_eq!(c.window(), 8);
        // Force into congestion avoidance and check ~+1 per window of acks.
        c.on_fast_retransmit(); // cwnd = ssthresh = 4
        assert_eq!(c.window(), 4);
        c.on_ack(4);
        assert!(c.cwnd() > 4.9 && c.cwnd() < 5.2, "cwnd={}", c.cwnd());
    }

    #[test]
    fn loss_responses() {
        let mut c = CongestionWindow::new(32.0, 1024.0);
        c.on_fast_retransmit();
        assert_eq!(c.cwnd(), 16.0);
        assert_eq!(c.ssthresh(), 16.0);
        let mut c = CongestionWindow::new(32.0, 1024.0);
        c.on_timeout();
        assert_eq!(c.cwnd(), 1.0);
        assert_eq!(c.ssthresh(), 16.0);
        assert_eq!(c.window(), 1);
    }

    #[test]
    fn window_capped() {
        let mut c = CongestionWindow::new(4.0, 16.0);
        c.on_ack(10_000);
        assert_eq!(c.window(), 16);
    }

    #[test]
    fn rtt_estimator_converges_and_backs_off() {
        let mut r = RttEstimator::new(200, 50, 2000);
        assert_eq!(r.rto_ms(), 200); // no samples yet
        for _ in 0..50 {
            r.sample(100.0);
        }
        let srtt = r.srtt_ms().unwrap();
        assert!((srtt - 100.0).abs() < 1.0, "srtt={srtt}");
        assert!(r.rto_ms() >= 100 && r.rto_ms() <= 160, "rto={}", r.rto_ms());
        let before = r.rto_ms();
        r.on_timeout();
        assert!(r.rto_ms() >= before * 2 - 1);
        r.sample(100.0); // a fresh sample clears backoff
        assert!(r.rto_ms() < before * 2);
    }

    #[test]
    fn rto_clamped() {
        let mut r = RttEstimator::new(200, 50, 2000);
        r.sample(1.0);
        assert_eq!(r.rto_ms(), 50);
        let mut r = RttEstimator::new(200, 50, 2000);
        r.sample(100_000.0);
        assert_eq!(r.rto_ms(), 2000);
    }
}
