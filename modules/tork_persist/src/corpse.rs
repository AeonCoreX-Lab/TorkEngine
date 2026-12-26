//! Persistent corpses and dropped items: decay stages over game
//! time, lootability, and scavenger attraction that peaks while a
//! corpse is fresh/rotting and fades to bones.

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DecayStage {
    Fresh,
    Rotting,
    Skeletal,
    Dust,
}

impl DecayStage {
    /// Stage boundaries in game hours since death.
    pub fn from_age_hours(age: f32) -> Self {
        if age < 6.0 {
            DecayStage::Fresh
        } else if age < 72.0 {
            DecayStage::Rotting
        } else if age < 720.0 {
            DecayStage::Skeletal
        } else {
            DecayStage::Dust
        }
    }
    /// How strongly scavengers are drawn, in [0,1].
    pub fn scavenger_attraction(self) -> f32 {
        match self {
            DecayStage::Fresh => 0.6,
            DecayStage::Rotting => 1.0,
            DecayStage::Skeletal => 0.15,
            DecayStage::Dust => 0.0,
        }
    }
    pub fn lootable(self) -> bool {
        self != DecayStage::Dust
    }
}

#[derive(Clone, Debug)]
pub struct PersistentBody {
    pub id: u64,
    pub pos: [f32; 3],
    /// Game-time hour of death/drop.
    pub born_hour: f64,
    pub is_corpse: bool,
    /// Item ids still on the body.
    pub items: Vec<u32>,
    /// Faction of the deceased (for witness/reputation hooks).
    pub faction: u32,
    pub looted: bool,
}

impl PersistentBody {
    pub fn corpse(id: u64, pos: [f32; 3], now_hour: f64, faction: u32, items: Vec<u32>) -> Self {
        Self { id, pos, born_hour: now_hour, is_corpse: true, items, faction, looted: false }
    }
    pub fn dropped_item(id: u64, pos: [f32; 3], now_hour: f64, item: u32) -> Self {
        Self { id, pos, born_hour: now_hour, is_corpse: false, items: vec![item], faction: 0, looted: false }
    }
    pub fn age_hours(&self, now_hour: f64) -> f32 {
        (now_hour - self.born_hour).max(0.0) as f32
    }
    pub fn stage(&self, now_hour: f64) -> DecayStage {
        if self.is_corpse {
            DecayStage::from_age_hours(self.age_hours(now_hour))
        } else if self.age_hours(now_hour) < 720.0 {
            DecayStage::Fresh // items weather much slower
        } else {
            DecayStage::Dust
        }
    }
    pub fn attraction(&self, now_hour: f64) -> f32 {
        if self.is_corpse {
            self.stage(now_hour).scavenger_attraction()
        } else {
            0.0
        }
    }
    /// Take all items; returns them. Empty when already looted/dust.
    pub fn loot(&mut self, now_hour: f64) -> Vec<u32> {
        if self.looted || !self.stage(now_hour).lootable() {
            return Vec::new();
        }
        self.looted = true;
        std::mem::take(&mut self.items)
    }
}

/// Total scavenger draw at a point: sum of nearby corpses'
/// attraction with distance falloff. The encounter director uses
/// this to decide whether scavengers show up.
pub fn scavenger_pressure(bodies: &[PersistentBody], point: [f32; 3], now_hour: f64, radius: f32) -> f32 {
    let mut total = 0.0f32;
    for b in bodies {
        let a = b.attraction(now_hour);
        if a <= 0.0 {
            continue;
        }
        let dx = b.pos[0] - point[0];
        let dz = b.pos[2] - point[2];
        let dist = (dx * dx + dz * dz).sqrt();
        if dist < radius {
            total += a * (1.0 - dist / radius);
        }
    }
    total
}
