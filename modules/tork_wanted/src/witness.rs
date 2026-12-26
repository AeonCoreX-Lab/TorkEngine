//! Witness perception, report delay, and description memory.

/// What a witness remembers about a suspect. Colours/kinds are
/// opaque ids from the game's palette/vehicle catalogue.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VehicleDesc {
    pub color: u32,
    pub kind: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Description {
    pub vehicle: Option<VehicleDesc>,
    pub clothing_color: u32,
    pub masked: bool,
}

/// A report that will reach dispatch at `report_at` (seconds,
/// caller's clock), with the witness's confidence 0..1.
#[derive(Clone, Copy, Debug)]
pub struct ScheduledReport {
    pub report_at: f64,
    pub confidence: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Witness {
    pub pos: [f32; 2],
    /// How far this witness can perceive an event, metres.
    pub view_range_m: f32,
    /// Base reaction time before starting to report, seconds.
    pub reaction_s: f32,
}

impl Witness {
    pub fn new(pos: [f32; 2]) -> Witness {
        Witness {
            pos,
            view_range_m: 60.0,
            reaction_s: 1.5,
        }
    }

    /// Perceive an event at `event_pos`. `visibility` is 0..1
    /// (lighting, occlusion, facing — computed by the caller).
    /// Returns `None` if the event is out of range or effectively
    /// invisible; otherwise a report scheduled after a delay that
    /// grows with distance and poor visibility: a far, half-seen
    /// event takes seconds longer to be phoned in than a clear one
    /// under the witness's nose.
    pub fn observe(
        &self,
        event_pos: [f32; 2],
        visibility: f32,
        now: f64,
    ) -> Option<ScheduledReport> {
        let dx = event_pos[0] - self.pos[0];
        let dz = event_pos[1] - self.pos[1];
        let dist = (dx * dx + dz * dz).sqrt();
        let vis = visibility.clamp(0.0, 1.0);
        if dist > self.view_range_m || vis < 0.15 {
            return None;
        }
        let range_frac = dist / self.view_range_m.max(1e-6);
        let delay = self.reaction_s + range_frac * 2.0 + (1.0 - vis) * 3.0;
        let confidence = (vis * (1.0 - 0.5 * range_frac)).clamp(0.0, 1.0);
        Some(ScheduledReport {
            report_at: now + delay as f64,
            confidence,
        })
    }
}

/// A stored description whose confidence decays with a half-life.
#[derive(Clone, Copy, Debug)]
pub struct WitnessMemory {
    pub description: Description,
    pub confidence: f32,
    last_update: f64,
}

impl WitnessMemory {
    pub fn new(description: Description, confidence: f32, now: f64) -> WitnessMemory {
        WitnessMemory {
            description,
            confidence: confidence.clamp(0.0, 1.0),
            last_update: now,
        }
    }

    /// Decay confidence to time `now` (exponential, given
    /// half-life in seconds). Returns the new confidence.
    pub fn decay_to(&mut self, now: f64, half_life_s: f64) -> f32 {
        let dt = (now - self.last_update).max(0.0);
        if half_life_s > 0.0 && dt > 0.0 {
            self.confidence *= 0.5_f64.powf(dt / half_life_s) as f32;
        }
        self.last_update = now;
        self.confidence
    }

    /// How well a suspect matches the remembered description,
    /// 0..1, scaled by current confidence. A masked suspect is
    /// harder to match on clothing; a vehicle mismatch hurts most
    /// when the witness actually saw a vehicle.
    pub fn match_score(&self, suspect: &Description) -> f32 {
        let mut score = 0.0;
        let mut weight = 0.0;
        // Clothing: always observed, but a mask blurs the read.
        weight += 1.0;
        if suspect.clothing_color == self.description.clothing_color {
            score += if self.description.masked { 0.5 } else { 1.0 };
        }
        if let Some(seen) = self.description.vehicle {
            weight += 2.0;
            if let Some(theirs) = suspect.vehicle {
                if theirs.kind == seen.kind {
                    score += 1.0;
                }
                if theirs.color == seen.color {
                    score += 1.0;
                }
            }
        }
        if weight <= 0.0 {
            return 0.0;
        }
        (score / weight) * self.confidence
    }
}
