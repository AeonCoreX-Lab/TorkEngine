//! 128-tick server simulation clock and sub-tick input timestamps.
//!
//! The server simulates at a fixed [`TICK_RATE_HZ`] (128 Hz, one tick every
//! 7.8125 ms). Client inputs carry a *sub-tick* timestamp ([`SimTime`],
//! microsecond resolution since match start) so a shot fired between two
//! ticks is validated against the world as it was at that exact moment,
//! not snapped to the nearest tick. This is the same idea competitive
//! shooters describe as "sub-tick" input handling; the implementation here
//! is TorkEngine's own.
//!
//! Time is caller-driven: the engine feeds a monotonic microsecond clock
//! into [`TickClock::advance`] and runs however many fixed ticks are due.
//! Nothing here reads the wall clock, which keeps tests deterministic.

/// Fixed server simulation rate.
pub const TICK_RATE_HZ: u64 = 128;

/// Nominal tick duration in microseconds, truncated (7_812). Prefer
/// [`tick_start_us`] for exact conversions — 1_000_000 / 128 = 7_812.5,
/// so multiplying this constant accumulates drift.
pub const TICK_DURATION_US: u64 = 1_000_000 / TICK_RATE_HZ;

/// Exact start time (microseconds since match start) of `tick`.
///
/// Uses rational arithmetic (`tick * 1_000_000 / 128`) so there is no
/// drift over a long match: tick 128 starts at exactly 1_000_000 us.
pub fn tick_start_us(tick: u64) -> u64 {
    ((tick as u128 * 1_000_000) / TICK_RATE_HZ as u128) as u64
}

/// A sub-tick simulation timestamp: microseconds since match start.
///
/// Two inputs inside the same tick still order correctly by `micros`,
/// which is what lag compensation needs to rewind to the shot moment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SimTime {
    pub micros: u64,
}

impl SimTime {
    pub const ZERO: SimTime = SimTime { micros: 0 };

    pub fn from_micros(micros: u64) -> Self {
        SimTime { micros }
    }

    /// Start of the given tick.
    pub fn from_tick(tick: u64) -> Self {
        SimTime {
            micros: tick_start_us(tick),
        }
    }

    /// Tick this timestamp falls in (floor).
    pub fn tick(&self) -> u64 {
        ((self.micros as u128 * TICK_RATE_HZ as u128) / 1_000_000) as u64
    }

    /// Fraction through the current tick, in `[0.0, 1.0)`.
    pub fn tick_fraction(&self) -> f64 {
        let start = tick_start_us(self.tick());
        let end = tick_start_us(self.tick() + 1);
        if end == start {
            return 0.0;
        }
        (self.micros - start) as f64 / (end - start) as f64
    }

    /// Signed difference `self - other` in microseconds.
    pub fn diff_us(&self, other: SimTime) -> i64 {
        self.micros as i64 - other.micros as i64
    }

    pub fn add_us(&self, us: u64) -> SimTime {
        SimTime {
            micros: self.micros.saturating_add(us),
        }
    }

    pub fn saturating_sub_us(&self, us: u64) -> SimTime {
        SimTime {
            micros: self.micros.saturating_sub(us),
        }
    }
}

/// Fixed-timestep accumulator clock.
///
/// Feed it a monotonic microsecond time; it reports how many whole
/// 128 Hz ticks are due. A cap (`max_ticks_per_advance`) prevents the
/// spiral of death after a hitch: excess accumulated time is dropped
/// (and counted in [`TickClock::dropped_us`]) rather than simulated.
#[derive(Clone, Debug)]
pub struct TickClock {
    tick: u64,
    last_us: Option<u64>,
    accumulator_us: u64,
    max_ticks_per_advance: u32,
    dropped_us: u64,
}

impl Default for TickClock {
    fn default() -> Self {
        Self::new()
    }
}

impl TickClock {
    pub fn new() -> Self {
        TickClock {
            tick: 0,
            last_us: None,
            accumulator_us: 0,
            max_ticks_per_advance: 8,
            dropped_us: 0,
        }
    }

    pub fn with_max_ticks_per_advance(mut self, max: u32) -> Self {
        self.max_ticks_per_advance = max.max(1);
        self
    }

    /// Current simulation tick (the next tick to simulate is this one;
    /// after `advance` returns `n`, the caller simulates ticks
    /// `tick()-n .. tick()`).
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// Simulation time at the start of the current tick.
    pub fn now(&self) -> SimTime {
        SimTime::from_tick(self.tick)
    }

    /// Leftover sub-tick time, for render interpolation alpha in `[0,1)`.
    pub fn interpolation_alpha(&self) -> f64 {
        let start = tick_start_us(self.tick);
        let end = tick_start_us(self.tick + 1);
        if end == start {
            return 0.0;
        }
        (self.accumulator_us as f64 / (end - start) as f64).min(1.0)
    }

    /// Total microseconds discarded by the spiral-of-death cap.
    pub fn dropped_us(&self) -> u64 {
        self.dropped_us
    }

    /// Advance to monotonic time `now_us` (microseconds, arbitrary epoch;
    /// only differences matter). Returns the number of ticks due.
    ///
    /// The first call only establishes the epoch and returns 0.
    /// Non-monotonic input is ignored (returns 0, epoch unchanged).
    pub fn advance(&mut self, now_us: u64) -> u32 {
        let last = match self.last_us {
            None => {
                self.last_us = Some(now_us);
                return 0;
            }
            Some(last) => last,
        };
        if now_us <= last {
            return 0;
        }
        self.last_us = Some(now_us);
        self.accumulator_us += now_us - last;

        // Count whole ticks using exact tick boundaries so the half-
        // microsecond per tick never drifts.
        let mut due: u32 = 0;
        loop {
            let tick_len = tick_start_us(self.tick + 1) - tick_start_us(self.tick);
            if self.accumulator_us < tick_len {
                break;
            }
            if due >= self.max_ticks_per_advance {
                // Spiral-of-death cap: drop the backlog, keep the
                // sub-tick remainder so phase is preserved.
                let keep = self.accumulator_us % tick_len;
                self.dropped_us += self.accumulator_us - keep;
                self.accumulator_us = keep;
                break;
            }
            self.accumulator_us -= tick_len;
            self.tick += 1;
            due += 1;
        }
        due
    }
}

/// Verdict for a client-stamped input arriving at the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StampVerdict {
    /// Acceptable; `age_us` is how far behind server time the stamp is
    /// (0 if the stamp is exactly now or marginally ahead within
    /// tolerance).
    Ok { age_us: u64 },
    /// Stamp is ahead of server time by more than the tolerance —
    /// clock manipulation or a broken client clock. Reject.
    FromFuture { ahead_us: u64 },
    /// Stamp is older than the maximum accepted input age (e.g. older
    /// than the lag-compensation history). Reject rather than guess.
    TooOld { age_us: u64 },
}

/// Validate a sub-tick input timestamp against server time.
///
/// `future_tolerance_us` absorbs small clock-sync error (one tick,
/// ~7_813 us, is a sane default). `max_age_us` should match the
/// lag-compensation rewind limit so accepted shots are always
/// rewindable.
pub fn validate_stamp(
    stamp: SimTime,
    server_now: SimTime,
    future_tolerance_us: u64,
    max_age_us: u64,
) -> StampVerdict {
    let diff = stamp.diff_us(server_now); // >0 means stamp is in the future
    if diff > future_tolerance_us as i64 {
        return StampVerdict::FromFuture {
            ahead_us: diff as u64,
        };
    }
    let age_us = if diff < 0 { (-diff) as u64 } else { 0 };
    if age_us > max_age_us {
        return StampVerdict::TooOld { age_us };
    }
    StampVerdict::Ok { age_us }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tick_rate_is_128_and_boundaries_exact() {
        assert_eq!(TICK_RATE_HZ, 128);
        assert_eq!(tick_start_us(0), 0);
        assert_eq!(tick_start_us(1), 7_812); // 7812.5 truncated
        assert_eq!(tick_start_us(2), 15_625); // exact again
        assert_eq!(tick_start_us(128), 1_000_000); // no drift after 1 s
        assert_eq!(tick_start_us(128 * 3600), 3_600_000_000); // nor after 1 h
    }

    #[test]
    fn sim_time_tick_and_fraction() {
        let t = SimTime::from_micros(1_000_000);
        assert_eq!(t.tick(), 128);
        assert_eq!(t.tick_fraction(), 0.0);
        // Halfway through tick 0.
        let mid = SimTime::from_micros(3_906);
        assert_eq!(mid.tick(), 0);
        assert!((mid.tick_fraction() - 0.5).abs() < 0.01);
        // Sub-tick ordering: same tick, different micros.
        assert!(SimTime::from_micros(100) < SimTime::from_micros(200));
        assert_eq!(
            SimTime::from_micros(100).tick(),
            SimTime::from_micros(200).tick()
        );
    }

    #[test]
    fn clock_advances_whole_ticks_only() {
        let mut clock = TickClock::new();
        assert_eq!(clock.advance(1_000_000), 0); // epoch only
        assert_eq!(clock.advance(1_003_000), 0); // 3 ms < one tick
        assert_eq!(clock.advance(1_008_000), 1); // crosses 7.8125 ms
        assert_eq!(clock.tick(), 1);
        // One full second later: exactly 128 ticks, but capped at 8.
        let due = clock.advance(2_008_000);
        assert_eq!(due, 8);
        assert!(clock.dropped_us() > 0);
    }

    #[test]
    fn clock_128_ticks_per_second_without_cap() {
        let mut clock = TickClock::new().with_max_ticks_per_advance(1000);
        clock.advance(0);
        let mut total = 0u32;
        // Feed 10 ms frames for one second.
        for i in 1..=100u64 {
            total += clock.advance(i * 10_000);
        }
        assert_eq!(total, 128);
        assert_eq!(clock.tick(), 128);
        assert_eq!(clock.dropped_us(), 0);
    }

    #[test]
    fn clock_ignores_non_monotonic_time() {
        let mut clock = TickClock::new();
        clock.advance(500_000);
        assert_eq!(clock.advance(400_000), 0);
        assert_eq!(clock.tick(), 0);
        // Epoch was not moved backwards: 7_813 us past the original
        // epoch is exactly one tick.
        assert_eq!(clock.advance(507_813), 1);
    }

    #[test]
    fn stamp_validation_future_old_and_ok() {
        let now = SimTime::from_micros(1_000_000);
        let tol = TICK_DURATION_US;
        let max_age = 200_000;
        assert_eq!(
            validate_stamp(SimTime::from_micros(950_000), now, tol, max_age),
            StampVerdict::Ok { age_us: 50_000 }
        );
        // Slightly ahead, within tolerance: ok, age 0.
        assert_eq!(
            validate_stamp(SimTime::from_micros(1_005_000), now, tol, max_age),
            StampVerdict::Ok { age_us: 0 }
        );
        assert_eq!(
            validate_stamp(SimTime::from_micros(1_100_000), now, tol, max_age),
            StampVerdict::FromFuture { ahead_us: 100_000 }
        );
        assert_eq!(
            validate_stamp(SimTime::from_micros(700_000), now, tol, max_age),
            StampVerdict::TooOld { age_us: 300_000 }
        );
    }
}
