//! Utility AI: score candidate behaviours from normalised inputs
//! through response curves, then pick the best (with inertia so an
//! agent does not thrash between near-equal options every tick).

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Curve {
    Linear,
    /// x^n — emphasises high inputs.
    Power(f32),
    /// 1 - (1-x)^n — saturates early.
    InversePower(f32),
    /// Smoothstep S-curve.
    Smooth,
    /// 1 below the threshold, 0 above (urgency switches).
    StepBelow(f32),
}

impl Curve {
    pub fn eval(self, x: f32) -> f32 {
        let x = x.clamp(0.0, 1.0);
        match self {
            Curve::Linear => x,
            Curve::Power(n) => x.powf(n.max(0.0)),
            Curve::InversePower(n) => 1.0 - (1.0 - x).powf(n.max(0.0)),
            Curve::Smooth => x * x * (3.0 - 2.0 * x),
            Curve::StepBelow(t) => {
                if x < t {
                    1.0
                } else {
                    0.0
                }
            }
        }
    }
}

/// One consideration: reads input `input` (index into the caller's
/// input slice), shapes it, weights it.
#[derive(Clone, Copy, Debug)]
pub struct Consideration {
    pub input: usize,
    pub curve: Curve,
    pub weight: f32,
    /// When true the shaped value is inverted (1 - v) first.
    pub invert: bool,
}

impl Consideration {
    pub fn new(input: usize, curve: Curve, weight: f32) -> Self {
        Self { input, curve, weight, invert: false }
    }
    pub fn inverted(mut self) -> Self {
        self.invert = true;
        self
    }
    fn score(&self, inputs: &[f32]) -> f32 {
        let raw = inputs.get(self.input).copied().unwrap_or(0.0).clamp(0.0, 1.0);
        let v = if self.invert { 1.0 - raw } else { raw };
        self.curve.eval(v) * self.weight
    }
}

#[derive(Clone, Debug)]
pub struct Behaviour {
    pub name: &'static str,
    pub considerations: Vec<Consideration>,
    /// Flat bonus added before comparison (personality bias).
    pub bias: f32,
}

impl Behaviour {
    pub fn new(name: &'static str, considerations: Vec<Consideration>) -> Self {
        Self { name, considerations, bias: 0.0 }
    }

    /// Weighted geometric mean of considerations (a single zero
    /// vetoes the behaviour), plus bias. Empty list scores `bias`.
    pub fn score(&self, inputs: &[f32]) -> f32 {
        if self.considerations.is_empty() {
            return self.bias;
        }
        let mut product = 1.0f32;
        let mut weight_sum = 0.0f32;
        for c in &self.considerations {
            let s = c.score(inputs);
            if s <= 0.0 {
                return self.bias;
            }
            product *= s;
            weight_sum += c.weight.abs();
        }
        // Compensation factor (standard utility-AI practice): keeps
        // behaviours with more considerations comparable.
        let n = self.considerations.len() as f32;
        let mean = product.powf(1.0 / n);
        let compensated = mean + (1.0 - mean) * (1.0 - 1.0 / n) * mean;
        let _ = weight_sum;
        compensated + self.bias
    }
}

/// Picks the highest-scoring behaviour. `current` gets an inertia
/// bonus so ties/near-ties keep the running behaviour.
pub fn choose(behaviours: &[Behaviour], inputs: &[f32], current: Option<usize>, inertia: f32) -> Option<usize> {
    let mut best: Option<usize> = None;
    let mut best_score = f32::NEG_INFINITY;
    for (i, b) in behaviours.iter().enumerate() {
        let mut s = b.score(inputs);
        if Some(i) == current {
            s += inertia;
        }
        if s > best_score {
            best_score = s;
            best = Some(i);
        }
    }
    best
}
