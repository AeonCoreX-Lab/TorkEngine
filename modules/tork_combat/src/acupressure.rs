//! Acupressure (dianxue) point strikes: hitting a named point
//! applies a timed status effect. Re-striking the same point
//! refreshes its duration (never stacks magnitude — one sealed
//! meridian is sealed). Different points combine, and the
//! combined multipliers are what gameplay queries.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Acupoint {
    /// Legs sealed: movement slowed hard.
    LegMeridian,
    /// Qi circulation blocked: chi/energy regen stops.
    QiGate,
    /// Arm meridian: outgoing damage reduced.
    ArmMeridian,
    /// Dizziness point: aim/turn rate reduced, brief.
    TemplePoint,
    /// Breath point: stamina regen reduced.
    BreathPoint,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StatusEffect {
    pub point: Acupoint,
    pub remaining: f32,
    /// Multiplier this effect applies while active (meaning
    /// depends on the point; see `Modifiers`).
    pub magnitude: f32,
}

/// Combined gameplay multipliers from all active effects.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Modifiers {
    pub move_speed: f32,
    pub chi_regen: f32,
    pub damage_dealt: f32,
    pub turn_rate: f32,
    pub stamina_regen: f32,
}

impl Default for Modifiers {
    fn default() -> Self {
        Modifiers {
            move_speed: 1.0,
            chi_regen: 1.0,
            damage_dealt: 1.0,
            turn_rate: 1.0,
            stamina_regen: 1.0,
        }
    }
}

/// Default duration/magnitude per point (tuning seeds).
fn defaults(point: Acupoint) -> (f32, f32) {
    match point {
        Acupoint::LegMeridian => (3.0, 0.35),
        Acupoint::QiGate => (4.0, 0.0),
        Acupoint::ArmMeridian => (3.5, 0.55),
        Acupoint::TemplePoint => (1.6, 0.4),
        Acupoint::BreathPoint => (5.0, 0.3),
    }
}

#[derive(Debug, Clone, Default)]
pub struct AcupressureState {
    effects: Vec<StatusEffect>,
}

impl AcupressureState {
    pub fn new() -> Self {
        AcupressureState { effects: Vec::new() }
    }

    /// Strike a point with default tuning. Refreshes duration if
    /// already active; magnitude does not stack.
    pub fn strike(&mut self, point: Acupoint) {
        let (duration, magnitude) = defaults(point);
        self.strike_with(point, duration, magnitude);
    }

    pub fn strike_with(&mut self, point: Acupoint, duration: f32, magnitude: f32) {
        if let Some(existing) = self.effects.iter_mut().find(|e| e.point == point) {
            existing.remaining = existing.remaining.max(duration.max(0.0));
            existing.magnitude = magnitude;
        } else {
            self.effects.push(StatusEffect {
                point,
                remaining: duration.max(0.0),
                magnitude,
            });
        }
    }

    pub fn is_active(&self, point: Acupoint) -> bool {
        self.effects.iter().any(|e| e.point == point && e.remaining > 0.0)
    }

    pub fn active_count(&self) -> usize {
        self.effects.iter().filter(|e| e.remaining > 0.0).count()
    }

    /// Advance timers; expired effects are removed. Returns the
    /// points that expired this tick (for UI/audio cues).
    pub fn tick(&mut self, dt: f32) -> Vec<Acupoint> {
        let mut expired = Vec::new();
        for effect in self.effects.iter_mut() {
            effect.remaining -= dt.max(0.0);
        }
        self.effects.retain(|e| {
            if e.remaining <= 0.0 {
                expired.push(e.point);
                false
            } else {
                true
            }
        });
        expired
    }

    /// Clear everything (meridian unsealed by ally / respawn).
    pub fn clear(&mut self) {
        self.effects.clear();
    }

    pub fn modifiers(&self) -> Modifiers {
        let mut m = Modifiers::default();
        for effect in &self.effects {
            if effect.remaining <= 0.0 {
                continue;
            }
            match effect.point {
                Acupoint::LegMeridian => m.move_speed *= effect.magnitude,
                Acupoint::QiGate => m.chi_regen *= effect.magnitude,
                Acupoint::ArmMeridian => m.damage_dealt *= effect.magnitude,
                Acupoint::TemplePoint => m.turn_rate *= effect.magnitude,
                Acupoint::BreathPoint => m.stamina_regen *= effect.magnitude,
            }
        }
        m
    }
}
