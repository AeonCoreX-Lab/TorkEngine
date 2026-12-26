//! Seasonal migration of herds / flocks / schools.
//!
//! Each herd owns one waypoint per season and walks toward the
//! current season's waypoint at its own speed, optionally departing
//! some days after the season turns (staggered migration waves
//! instead of every herd in the world moving on the same morning).
//! Positions are plain `[f32; 3]` world coordinates; pathfinding
//! around terrain is the nav module's job — this module answers
//! "where is the herd heading, and has it arrived?".

use crate::clamp_f64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Season {
    Spring,
    Summer,
    Autumn,
    Winter,
}

impl Season {
    pub const ALL: [Season; 4] = [
        Season::Spring,
        Season::Summer,
        Season::Autumn,
        Season::Winter,
    ];

    /// Season for a day-of-year in a year of `year_length_days`
    /// (four equal quarters; day 0 is the first day of spring).
    pub fn from_day(day_of_year: f64, year_length_days: f64) -> Season {
        let year = if year_length_days > 0.0 {
            year_length_days
        } else {
            360.0
        };
        let d = day_of_year.rem_euclid(year);
        let quarter = ((d / year) * 4.0).floor() as usize;
        Season::ALL[quarter.min(3)]
    }

    pub fn index(self) -> usize {
        match self {
            Season::Spring => 0,
            Season::Summer => 1,
            Season::Autumn => 2,
            Season::Winter => 3,
        }
    }

    pub fn next(self) -> Season {
        Season::ALL[(self.index() + 1) % 4]
    }
}

pub type HerdId = u32;

#[derive(Debug, Clone)]
pub struct Herd {
    pub id: HerdId,
    /// Species id in the food chain (opaque here).
    pub species: u32,
    pub size: u32,
    pub position: [f32; 3],
    /// Destination per season, indexed by `Season::index`.
    pub waypoints: [[f32; 3]; 4],
    /// World units travelled per game day.
    pub speed_per_day: f32,
    /// Days after a season turn before this herd departs.
    pub departure_delay_days: f64,
    /// True while travelling toward the seasonal waypoint.
    pub in_transit: bool,
}

impl Herd {
    pub fn new(
        id: HerdId,
        species: u32,
        size: u32,
        start: [f32; 3],
        waypoints: [[f32; 3]; 4],
        speed_per_day: f32,
    ) -> Self {
        Herd {
            id,
            species,
            size,
            position: start,
            waypoints,
            speed_per_day: speed_per_day.max(0.0),
            departure_delay_days: 0.0,
            in_transit: false,
        }
    }

    pub fn with_delay(mut self, days: f64) -> Self {
        self.departure_delay_days = days.max(0.0);
        self
    }

    pub fn target(&self, season: Season) -> [f32; 3] {
        self.waypoints[season.index()]
    }

    pub fn distance_to_target(&self, season: Season) -> f32 {
        dist(self.position, self.target(season))
    }

    /// Days until arrival at current speed (0 if already there,
    /// infinite if the herd cannot move).
    pub fn eta_days(&self, season: Season) -> f64 {
        let d = self.distance_to_target(season) as f64;
        if d < 0.01 {
            0.0
        } else if self.speed_per_day <= 0.0 {
            f64::INFINITY
        } else {
            d / self.speed_per_day as f64
        }
    }
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let dz = b[2] - a[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// All migrating herds plus the calendar they migrate by.
#[derive(Debug)]
pub struct MigrationSystem {
    herds: Vec<Herd>,
    pub year_length_days: f64,
    /// Current day within the year, in `[0, year_length_days)`.
    pub day_of_year: f64,
    pub years_elapsed: u64,
}

impl Default for MigrationSystem {
    fn default() -> Self {
        MigrationSystem::new(360.0)
    }
}

impl MigrationSystem {
    pub fn new(year_length_days: f64) -> Self {
        MigrationSystem {
            herds: Vec::new(),
            year_length_days: if year_length_days > 0.0 {
                year_length_days
            } else {
                360.0
            },
            day_of_year: 0.0,
            years_elapsed: 0,
        }
    }

    pub fn add_herd(&mut self, herd: Herd) {
        self.herds.push(herd);
    }

    pub fn herds(&self) -> &[Herd] {
        &self.herds
    }

    pub fn herd(&self, id: HerdId) -> Option<&Herd> {
        self.herds.iter().find(|h| h.id == id)
    }

    pub fn season(&self) -> Season {
        Season::from_day(self.day_of_year, self.year_length_days)
    }

    /// Season a herd is *acting on*: its departure delay shifts its
    /// personal calendar back, so just after a season turn a delayed
    /// herd still heads for (or stays at) last season's waypoint.
    fn effective_season(&self, herd: &Herd) -> Season {
        Season::from_day(
            self.day_of_year - herd.departure_delay_days,
            self.year_length_days,
        )
    }

    /// Advance time; every herd walks toward its effective seasonal
    /// waypoint. Returns ids of herds that arrived during this step.
    pub fn step(&mut self, dt_days: f64) -> Vec<HerdId> {
        let dt = clamp_f64(dt_days, 0.0, 3650.0);
        let mut arrived = Vec::new();
        if dt == 0.0 {
            return arrived;
        }
        // Sub-step at <= 1 day so season turns mid-jump are honoured.
        let mut remaining = dt;
        while remaining > 0.0 {
            let sub = remaining.min(1.0);
            self.day_of_year += sub;
            if self.day_of_year >= self.year_length_days {
                self.years_elapsed += (self.day_of_year / self.year_length_days).floor() as u64;
                self.day_of_year = self.day_of_year.rem_euclid(self.year_length_days);
            }
            for i in 0..self.herds.len() {
                let season = {
                    let herd = &self.herds[i];
                    Season::from_day(
                        self.day_of_year - herd.departure_delay_days,
                        self.year_length_days,
                    )
                };
                let herd = &mut self.herds[i];
                let target = herd.target(season);
                let d = dist(herd.position, target);
                let travel = herd.speed_per_day * sub as f32;
                if d < 0.01 {
                    if herd.in_transit {
                        herd.in_transit = false;
                        arrived.push(herd.id);
                    }
                } else if travel >= d {
                    herd.position = target;
                    if herd.in_transit {
                        arrived.push(herd.id);
                    }
                    herd.in_transit = false;
                } else {
                    let t = travel / d;
                    for axis in 0..3 {
                        herd.position[axis] += (target[axis] - herd.position[axis]) * t;
                    }
                    herd.in_transit = true;
                }
            }
            remaining -= sub;
        }
        arrived.sort_unstable();
        arrived.dedup();
        arrived
    }

    pub fn herds_in_transit(&self) -> usize {
        self.herds.iter().filter(|h| h.in_transit).count()
    }

    /// Size-weighted centroid of all herds of a species (for map
    /// markers / spawn streaming). `None` if the species has no herd.
    pub fn centroid(&self, species: u32) -> Option<[f32; 3]> {
        let mut total = 0f64;
        let mut acc = [0f64; 3];
        for h in self.herds.iter().filter(|h| h.species == species) {
            let w = h.size.max(1) as f64;
            total += w;
            for axis in 0..3 {
                acc[axis] += h.position[axis] as f64 * w;
            }
        }
        if total == 0.0 {
            None
        } else {
            Some([
                (acc[0] / total) as f32,
                (acc[1] / total) as f32,
                (acc[2] / total) as f32,
            ])
        }
    }

    /// Fraction of herds currently settled at their seasonal waypoint.
    pub fn settled_fraction(&self) -> f64 {
        if self.herds.is_empty() {
            return 1.0;
        }
        let settled = self
            .herds
            .iter()
            .filter(|h| h.distance_to_target(self.effective_season(h)) < 0.01)
            .count();
        settled as f64 / self.herds.len() as f64
    }
}
