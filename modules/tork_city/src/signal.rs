//! Traffic signal phases for a two-axis intersection.
//! Cycle: NS green -> NS yellow -> all red -> EW green ->
//! EW yellow -> all red. Deterministic function of time, with a
//! per-intersection offset so a grid does not pulse in unison.

use crate::geom::{clamp, finite};
use crate::lane::Axis;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalPhase {
    NorthSouthGreen,
    NorthSouthYellow,
    EastWestGreen,
    EastWestYellow,
    AllRed,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SignalTiming {
    pub green: f32,
    pub yellow: f32,
    pub all_red: f32,
    /// Phase offset in seconds for this intersection.
    pub offset: f32,
}
impl Default for SignalTiming {
    fn default() -> Self {
        Self { green: 20.0, yellow: 3.0, all_red: 1.0, offset: 0.0 }
    }
}

impl SignalTiming {
    pub fn cycle_length(&self) -> f32 {
        2.0 * (self.green.max(1.0) + self.yellow.max(0.0) + self.all_red.max(0.0))
    }
    fn cycle_time(&self, time: f32) -> f32 {
        let cycle = self.cycle_length();
        (finite(time) + finite(self.offset)).rem_euclid(cycle)
    }
    pub fn phase_at(&self, time: f32) -> SignalPhase {
        let (g, y, r) = (self.green.max(1.0), self.yellow.max(0.0), self.all_red.max(0.0));
        let t = self.cycle_time(time);
        if t < g {
            SignalPhase::NorthSouthGreen
        } else if t < g + y {
            SignalPhase::NorthSouthYellow
        } else if t < g + y + r {
            SignalPhase::AllRed
        } else if t < 2.0 * g + y + r {
            SignalPhase::EastWestGreen
        } else if t < 2.0 * g + 2.0 * y + r {
            SignalPhase::EastWestYellow
        } else {
            SignalPhase::AllRed
        }
    }
    /// May traffic on `axis` enter the intersection at `time`?
    /// Yellow counts as go only if already committed — the caller
    /// decides via `committed`; uncommitted traffic stops.
    pub fn can_go(&self, axis: Axis, time: f32, committed: bool) -> bool {
        match (axis, self.phase_at(time)) {
            (Axis::NorthSouth, SignalPhase::NorthSouthGreen) => true,
            (Axis::EastWest, SignalPhase::EastWestGreen) => true,
            (Axis::NorthSouth, SignalPhase::NorthSouthYellow) => committed,
            (Axis::EastWest, SignalPhase::EastWestYellow) => committed,
            _ => false,
        }
    }
    /// Seconds until `axis` next gets green (0 if green now).
    pub fn time_until_green(&self, axis: Axis, time: f32) -> f32 {
        let (g, y, r) = (self.green.max(1.0), self.yellow.max(0.0), self.all_red.max(0.0));
        let cycle = self.cycle_length();
        let t = self.cycle_time(time);
        let green_start = match axis {
            Axis::NorthSouth => 0.0,
            Axis::EastWest => g + y + r,
        };
        if t >= green_start && t < green_start + g {
            0.0
        } else {
            (green_start - t).rem_euclid(cycle)
        }
    }
    /// Pedestrians crossing parallel to `axis` traffic may start
    /// only during that axis's green (simplified; no flashing-hand
    /// clearance interval modelled).
    pub fn pedestrian_can_start(&self, axis: Axis, time: f32) -> bool {
        self.can_go(axis, time, false)
    }
    pub fn sanitised(self) -> Self {
        Self {
            green: clamp(self.green, 1.0, 300.0),
            yellow: clamp(self.yellow, 0.0, 30.0),
            all_red: clamp(self.all_red, 0.0, 30.0),
            offset: finite(self.offset),
        }
    }
}
