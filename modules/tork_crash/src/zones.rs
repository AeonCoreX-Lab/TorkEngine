//! Named damage zones with health and falloff damage.

use crate::deform::Vec3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoneState {
    Intact,
    Damaged,
    Critical,
    Destroyed,
}

/// One damageable region of a vehicle (engine, fuel tank, cabin,
/// each wheel...), a sphere in body-local space.
#[derive(Clone, Debug)]
pub struct DamageZone {
    pub name: String,
    pub center: Vec3,
    pub radius_m: f32,
    pub max_health: f32,
    pub health: f32,
}

impl DamageZone {
    pub fn new(name: &str, center: Vec3, radius_m: f32, max_health: f32) -> DamageZone {
        DamageZone {
            name: name.to_string(),
            center,
            radius_m,
            max_health,
            health: max_health,
        }
    }

    pub fn health_fraction(&self) -> f32 {
        if self.max_health > 0.0 {
            (self.health / self.max_health).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    pub fn state(&self) -> ZoneState {
        let f = self.health_fraction();
        if f <= 0.0 {
            ZoneState::Destroyed
        } else if f < 0.4 {
            ZoneState::Critical
        } else if f < 0.75 {
            ZoneState::Damaged
        } else {
            ZoneState::Intact
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct DamageZones {
    pub zones: Vec<DamageZone>,
}

impl DamageZones {
    pub fn new(zones: Vec<DamageZone>) -> DamageZones {
        DamageZones { zones }
    }

    pub fn zone(&self, name: &str) -> Option<&DamageZone> {
        self.zones.iter().find(|z| z.name == name)
    }

    /// Deal `amount` damage centred at `point` with the given
    /// radius: each zone takes damage scaled by linear falloff of
    /// the distance between the point and the zone centre over
    /// (radius + zone radius). Returns (zone name, damage dealt)
    /// for zones that took any.
    pub fn apply_damage(
        &mut self,
        point: Vec3,
        radius_m: f32,
        amount: f32,
    ) -> Vec<(String, f32)> {
        let mut dealt = Vec::new();
        if amount <= 0.0 {
            return dealt;
        }
        for z in &mut self.zones {
            let reach = radius_m + z.radius_m;
            if reach <= 0.0 {
                continue;
            }
            let dist = z.center.distance(point);
            let falloff = (1.0 - dist / reach).clamp(0.0, 1.0);
            if falloff <= 0.0 {
                continue;
            }
            let dmg = (amount * falloff).min(z.health);
            if dmg > 0.0 {
                z.health -= dmg;
                dealt.push((z.name.clone(), dmg));
            }
        }
        dealt
    }

    /// Overall integrity: health-weighted average fraction, 0..1.
    pub fn integrity(&self) -> f32 {
        let max: f32 = self.zones.iter().map(|z| z.max_health).sum();
        if max <= 0.0 {
            return 1.0;
        }
        let cur: f32 = self.zones.iter().map(|z| z.health.max(0.0)).sum();
        (cur / max).clamp(0.0, 1.0)
    }

    pub fn repair_all(&mut self) {
        for z in &mut self.zones {
            z.health = z.max_health;
        }
    }
}
