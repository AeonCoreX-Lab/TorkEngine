//! Character weathering: the journey shows on the body.
//!
//! Dirt, blood and sweat accumulate from what the character does and
//! where they go, and come off in water (RDR2's bath / river-wade
//! reset). Hair and beard grow over game days until cut/shaved.
//! Cloth wetness makes garments heavier, which is expressed as an
//! XPBD weight factor so the cloth solver (tork_xpbd) sags and
//! swings like wet fabric instead of dry.

use crate::clamp_f64;

/// What the character is currently exposed to. Rates are per hour at
/// full intensity; the caller maps gameplay (mud, combat, sprinting,
/// rain) onto these.
#[derive(Debug, Clone, Copy, Default)]
pub struct WeatheringEnvironment {
    /// 0..1 mud/dust exposure.
    pub dirt_exposure: f64,
    /// 0..1 bleeding (own wounds / close combat splatter).
    pub blood_exposure: f64,
    /// 0..1 exertion (sprint, fight, hot climate).
    pub exertion: f64,
    /// 0..1 rain intensity.
    pub rain: f64,
    /// In water up to the waist or deeper: washes and soaks.
    pub wading: bool,
    /// Fully submerged / swimming.
    pub swimming: bool,
}

/// Garment state feeding the cloth solver.
#[derive(Debug, Clone, Copy, Default)]
pub struct ClothState {
    /// 0 = bone dry, 1 = soaked through.
    pub wetness: f64,
    /// 0..1 caked dirt (stiffens fabric slightly).
    pub dirt: f64,
}

impl ClothState {
    /// Mass multiplier from absorbed water: a soaked garment weighs
    /// up to ~1.8x its dry mass.
    pub fn weight_factor(&self) -> f64 {
        1.0 + 0.8 * clamp_f64(self.wetness, 0.0, 1.0)
    }

    pub fn mass_kg(&self, dry_mass_kg: f64) -> f64 {
        dry_mass_kg.max(0.0) * self.weight_factor()
    }

    /// XPBD inverse-mass factor relative to dry cloth: heavier cloth
    /// resists constraint correction and hangs lower. Multiply the
    /// particle's dry inverse mass by this.
    pub fn xpbd_inverse_mass_factor(&self) -> f64 {
        1.0 / self.weight_factor()
    }

    /// Bending-stiffness multiplier: wet cloth clings (less stiff),
    /// caked dirt stiffens. Range roughly 0.55..1.3.
    pub fn stiffness_factor(&self) -> f64 {
        clamp_f64(
            1.0 - 0.45 * clamp_f64(self.wetness, 0.0, 1.0)
                + 0.3 * clamp_f64(self.dirt, 0.0, 1.0),
            0.3,
            1.5,
        )
    }
}

/// Full weathering state of one character.
#[derive(Debug, Clone)]
pub struct CharacterWeathering {
    /// 0..1 dirt coverage (shader dirt-mask opacity).
    pub dirt: f64,
    /// 0..1 blood coverage.
    pub blood: f64,
    /// 0..1 sweat sheen.
    pub sweat: f64,
    pub cloth: ClothState,
    pub hair_length_mm: f64,
    pub beard_length_mm: f64,
    /// mm per game day (human scalp hair ~0.35).
    pub hair_growth_mm_per_day: f64,
    pub beard_growth_mm_per_day: f64,
    pub max_hair_mm: f64,
    pub max_beard_mm: f64,
    /// Game days since last wash (for NPC comments / hygiene systems).
    pub days_since_wash: f64,
}

impl Default for CharacterWeathering {
    fn default() -> Self {
        CharacterWeathering {
            dirt: 0.0,
            blood: 0.0,
            sweat: 0.0,
            cloth: ClothState::default(),
            hair_length_mm: 40.0,
            beard_length_mm: 0.0,
            hair_growth_mm_per_day: 0.35,
            beard_growth_mm_per_day: 0.30,
            max_hair_mm: 600.0,
            max_beard_mm: 300.0,
            days_since_wash: 0.0,
        }
    }
}

impl CharacterWeathering {
    pub fn new() -> Self {
        CharacterWeathering::default()
    }

    /// Advance by `dt_hours` game hours under `env`.
    pub fn step(&mut self, dt_hours: f64, env: &WeatheringEnvironment) {
        let dt = clamp_f64(dt_hours, 0.0, 24.0 * 365.0);
        if dt == 0.0 {
            return;
        }
        let dirt_exp = clamp_f64(env.dirt_exposure, 0.0, 1.0);
        let blood_exp = clamp_f64(env.blood_exposure, 0.0, 1.0);
        let exertion = clamp_f64(env.exertion, 0.0, 1.0);
        let rain = clamp_f64(env.rain, 0.0, 1.0);

        // Accumulation saturates as coverage approaches 1.
        self.dirt += 0.10 * dirt_exp * (1.0 - self.dirt) * dt;
        self.blood += 0.35 * blood_exp * (1.0 - self.blood) * dt;
        self.sweat += 0.30 * exertion * (1.0 - self.sweat) * dt;
        // Sweat dries when idle; dried blood/dirt stay until washed.
        self.sweat -= 0.08 * (1.0 - exertion) * self.sweat * dt;

        // Rain rinses a little dirt/blood but soaks cloth.
        self.dirt -= 0.05 * rain * self.dirt * dt;
        self.blood -= 0.08 * rain * self.blood * dt;
        self.cloth.wetness += 0.6 * rain * (1.0 - self.cloth.wetness) * dt;
        self.cloth.dirt += 0.08 * dirt_exp * (1.0 - self.cloth.dirt) * dt;

        if env.wading || env.swimming {
            let wash = if env.swimming { 0.9 } else { 0.45 };
            self.wash(wash * (dt / (dt + 0.25)));
            self.cloth.wetness = 1.0;
        } else if rain == 0.0 {
            // Drying in dry air (faster when exerting / warm: caller
            // folds temperature into exertion if desired).
            let dry_rate = 0.10 + 0.05 * exertion;
            self.cloth.wetness -= dry_rate * self.cloth.wetness * dt;
        }

        let days = dt / 24.0;
        self.hair_length_mm =
            (self.hair_length_mm + self.hair_growth_mm_per_day * days).min(self.max_hair_mm);
        self.beard_length_mm =
            (self.beard_length_mm + self.beard_growth_mm_per_day * days).min(self.max_beard_mm);
        self.days_since_wash += days;
        self.clamp_all();
    }

    /// Wash with intensity 0..1 (1 = bath with soap). Dirt/blood come
    /// off proportionally; sweat goes entirely at any real wash.
    pub fn wash(&mut self, intensity: f64) {
        let i = clamp_f64(intensity, 0.0, 1.0);
        self.dirt *= 1.0 - 0.95 * i;
        self.blood *= 1.0 - 0.98 * i;
        self.sweat *= 1.0 - i;
        self.cloth.dirt *= 1.0 - 0.8 * i;
        if i > 0.3 {
            self.days_since_wash = 0.0;
        }
        self.clamp_all();
    }

    /// Barber: cut hair to a length (never grows hair by cutting).
    pub fn cut_hair(&mut self, length_mm: f64) {
        self.hair_length_mm = clamp_f64(length_mm, 0.0, self.hair_length_mm);
    }

    /// Shave the beard off (or trim to `length_mm` via `trim_beard`).
    pub fn shave(&mut self) {
        self.beard_length_mm = 0.0;
    }

    pub fn trim_beard(&mut self, length_mm: f64) {
        self.beard_length_mm = clamp_f64(length_mm, 0.0, self.beard_length_mm);
    }

    /// Beard stage 0..=4 for mesh/blendshape selection:
    /// clean, stubble, short, medium, long.
    pub fn beard_stage(&self) -> u8 {
        match self.beard_length_mm {
            x if x < 1.0 => 0,
            x if x < 5.0 => 1,
            x if x < 20.0 => 2,
            x if x < 60.0 => 3,
            _ => 4,
        }
    }

    /// Overall grime 0..1 for NPC reaction / hygiene checks.
    pub fn grime(&self) -> f64 {
        clamp_f64(
            0.45 * self.dirt + 0.35 * self.blood + 0.20 * self.sweat,
            0.0,
            1.0,
        )
    }

    fn clamp_all(&mut self) {
        self.dirt = clamp_f64(self.dirt, 0.0, 1.0);
        self.blood = clamp_f64(self.blood, 0.0, 1.0);
        self.sweat = clamp_f64(self.sweat, 0.0, 1.0);
        self.cloth.wetness = clamp_f64(self.cloth.wetness, 0.0, 1.0);
        self.cloth.dirt = clamp_f64(self.cloth.dirt, 0.0, 1.0);
        self.hair_length_mm = clamp_f64(self.hair_length_mm, 0.0, self.max_hair_mm);
        self.beard_length_mm = clamp_f64(self.beard_length_mm, 0.0, self.max_beard_mm);
    }
}
