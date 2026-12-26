//! 24-hour scheduler: daily routines keyed by time-of-day, with
//! wrap-around (a 22:00–06:00 sleep block), per-agent jitter and a
//! world clock that can run faster than real time.

/// Minutes in a day.
pub const DAY_MINUTES: f32 = 1440.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    Sleep,
    Eat,
    Work,
    Travel,
    Socialise,
    Patrol,
    Trade,
    Idle,
    Custom(u16),
}

#[derive(Clone, Copy, Debug)]
pub struct RoutineBlock {
    /// Start minute of day in [0, 1440).
    pub start: f32,
    /// End minute of day; `end <= start` wraps past midnight.
    pub end: f32,
    pub activity: Activity,
    /// Location id the agent should be at (caller-defined).
    pub location: u32,
}

impl RoutineBlock {
    pub fn new(start_h: f32, end_h: f32, activity: Activity, location: u32) -> Self {
        Self {
            start: (start_h * 60.0).rem_euclid(DAY_MINUTES),
            end: (end_h * 60.0).rem_euclid(DAY_MINUTES),
            activity,
            location,
        }
    }
    pub fn contains(&self, minute: f32) -> bool {
        let m = minute.rem_euclid(DAY_MINUTES);
        if self.end > self.start {
            m >= self.start && m < self.end
        } else {
            // Wraps midnight (or zero-length = whole day when equal
            // is treated as wrap, i.e. always active).
            m >= self.start || m < self.end
        }
    }
    pub fn duration_minutes(&self) -> f32 {
        let d = (self.end - self.start).rem_euclid(DAY_MINUTES);
        if d == 0.0 {
            DAY_MINUTES
        } else {
            d
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Routine {
    pub blocks: Vec<RoutineBlock>,
    /// Personal offset in minutes (early riser / night owl).
    pub jitter_minutes: f32,
}

impl Routine {
    pub fn new(blocks: Vec<RoutineBlock>) -> Self {
        Self { blocks, jitter_minutes: 0.0 }
    }
    /// First matching block wins; `None` means unscheduled (Idle).
    pub fn at(&self, minute_of_day: f32) -> Option<&RoutineBlock> {
        let m = (minute_of_day - self.jitter_minutes).rem_euclid(DAY_MINUTES);
        self.blocks.iter().find(|b| b.contains(m))
    }
    pub fn activity_at(&self, minute_of_day: f32) -> Activity {
        self.at(minute_of_day).map(|b| b.activity).unwrap_or(Activity::Idle)
    }
    /// Minutes until the current block ends (for cheap sleeping
    /// until the next transition in the abstract simulation).
    pub fn minutes_until_change(&self, minute_of_day: f32) -> f32 {
        let m = (minute_of_day - self.jitter_minutes).rem_euclid(DAY_MINUTES);
        let mut best = DAY_MINUTES;
        for b in &self.blocks {
            for edge in [b.start, b.end] {
                let d = (edge - m).rem_euclid(DAY_MINUTES);
                if d > 0.001 && d < best {
                    best = d;
                }
            }
        }
        best
    }
}

/// World clock. `minutes` counts from day 0, 00:00.
#[derive(Clone, Copy, Debug)]
pub struct WorldClock {
    pub minutes: f64,
    /// Game minutes per real second (60 = 1 game hour / real minute).
    pub rate: f32,
}

impl WorldClock {
    pub fn new(start_hour: f32, rate: f32) -> Self {
        Self { minutes: (start_hour * 60.0) as f64, rate }
    }
    pub fn advance(&mut self, dt_seconds: f32) {
        self.minutes += dt_seconds as f64 * self.rate as f64;
    }
    pub fn minute_of_day(&self) -> f32 {
        self.minutes.rem_euclid(DAY_MINUTES as f64) as f32
    }
    pub fn hour(&self) -> f32 {
        self.minute_of_day() / 60.0
    }
    pub fn day(&self) -> u64 {
        (self.minutes / DAY_MINUTES as f64).floor().max(0.0) as u64
    }
    /// 0 at midnight, 1 at noon, smooth — for lighting/ambient use.
    pub fn daylight(&self) -> f32 {
        let h = self.hour();
        ((h - 6.0) / 12.0 * std::f32::consts::PI).sin().clamp(0.0, 1.0)
    }
}
