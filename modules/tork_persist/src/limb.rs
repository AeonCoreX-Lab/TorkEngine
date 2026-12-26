//! Limb hit-zone damage model: per-limb health, crippling,
//! bleeding, and entry/exit wound records for persistent scars /
//! forensic inspection.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Limb {
    Head,
    Torso,
    ArmLeft,
    ArmRight,
    LegLeft,
    LegRight,
}

impl Limb {
    pub const ALL: [Limb; 6] = [
        Limb::Head,
        Limb::Torso,
        Limb::ArmLeft,
        Limb::ArmRight,
        Limb::LegLeft,
        Limb::LegRight,
    ];
    pub fn index(self) -> usize {
        self as usize
    }
    /// Damage multiplier: head/torso hits hurt more.
    pub fn vulnerability(self) -> f32 {
        match self {
            Limb::Head => 2.0,
            Limb::Torso => 1.2,
            _ => 0.8,
        }
    }
    pub fn vital(self) -> bool {
        matches!(self, Limb::Head | Limb::Torso)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Wound {
    pub limb: Limb,
    /// Entry point in body-local space.
    pub entry: [f32; 3],
    /// Exit point when the projectile passed through.
    pub exit: Option<[f32; 3]>,
    pub damage: f32,
    /// Game hour the wound was inflicted.
    pub at_hour: f64,
    pub bleeding_rate: f32,
}

impl Wound {
    pub fn through_and_through(&self) -> bool {
        self.exit.is_some()
    }
}

#[derive(Clone, Debug)]
pub struct Body {
    /// Per-limb health in [0, 100].
    pub limb_health: [f32; 6],
    pub wounds: Vec<Wound>,
    /// Total blood in [0, 100]; bleeding drains it.
    pub blood: f32,
}

impl Default for Body {
    fn default() -> Self {
        Self { limb_health: [100.0; 6], wounds: Vec::new(), blood: 100.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyState {
    Healthy,
    Wounded,
    Crippled, // a limb at 0
    Unconscious, // blood low or head at 0
    Dead,
}

impl Body {
    pub fn new() -> Self {
        Self::default()
    }

    /// Apply a hit. `penetration` in [0,1]: above 0.6 the round
    /// exits (entry/exit wound), below it lodges. Returns the wound.
    pub fn hit(
        &mut self,
        limb: Limb,
        entry: [f32; 3],
        direction: [f32; 3],
        damage: f32,
        penetration: f32,
        now_hour: f64,
    ) -> Wound {
        let applied = damage.max(0.0) * limb.vulnerability();
        let i = limb.index();
        self.limb_health[i] = (self.limb_health[i] - applied).clamp(0.0, 100.0);
        let exit = if penetration > 0.6 {
            let depth = 0.25 * penetration;
            Some([
                entry[0] + direction[0] * depth,
                entry[1] + direction[1] * depth,
                entry[2] + direction[2] * depth,
            ])
        } else {
            None
        };
        // Through wounds bleed faster; vital limbs fastest.
        let bleeding_rate = applied * 0.1 * if exit.is_some() { 1.5 } else { 1.0 }
            * if limb.vital() { 1.8 } else { 1.0 };
        let wound = Wound { limb, entry, exit, damage: applied, at_hour: now_hour, bleeding_rate };
        self.wounds.push(wound);
        wound
    }

    pub fn total_bleeding(&self) -> f32 {
        self.wounds.iter().map(|w| w.bleeding_rate).sum()
    }

    /// Advance bleeding/clotting by game hours. Wounds clot
    /// slowly (bleeding decays 15%/hour untreated), blood slowly regenerates when
    /// not bleeding.
    pub fn tick(&mut self, hours: f32) {
        let bleed = self.total_bleeding() * hours;
        self.blood = (self.blood - bleed).clamp(0.0, 100.0);
        let clot = 0.85f32.powf(hours.max(0.0));
        for w in &mut self.wounds {
            w.bleeding_rate *= clot;
        }
        if self.total_bleeding() < 0.01 && self.blood > 0.0 {
            self.blood = (self.blood + 2.0 * hours).min(100.0);
        }
    }

    /// Bandage: stop bleeding from the worst wound. Returns whether
    /// any wound was treated.
    pub fn bandage(&mut self) -> bool {
        match self.wounds.iter_mut().max_by(|a, b| a.bleeding_rate.total_cmp(&b.bleeding_rate)) {
            Some(w) if w.bleeding_rate > 0.0 => {
                w.bleeding_rate = 0.0;
                true
            }
            _ => false,
        }
    }

    pub fn crippled_limbs(&self) -> Vec<Limb> {
        Limb::ALL.into_iter().filter(|l| self.limb_health[l.index()] <= 0.0).collect()
    }

    /// Movement speed factor: crippled legs slow you down.
    pub fn move_factor(&self) -> f32 {
        let legs = (self.limb_health[Limb::LegLeft.index()]
            + self.limb_health[Limb::LegRight.index()])
            / 200.0;
        0.25 + 0.75 * legs
    }

    pub fn state(&self) -> BodyState {
        if self.blood <= 0.0
            || (self.limb_health[Limb::Head.index()] <= 0.0 && self.blood < 30.0)
            || self.limb_health[Limb::Torso.index()] <= 0.0 && self.blood < 20.0
        {
            BodyState::Dead
        } else if self.blood < 35.0 || self.limb_health[Limb::Head.index()] <= 0.0 {
            BodyState::Unconscious
        } else if !self.crippled_limbs().is_empty() {
            BodyState::Crippled
        } else if self.wounds.iter().any(|w| w.damage > 0.0)
            && self.limb_health.iter().any(|&h| h < 100.0)
        {
            BodyState::Wounded
        } else {
            BodyState::Healthy
        }
    }
}
