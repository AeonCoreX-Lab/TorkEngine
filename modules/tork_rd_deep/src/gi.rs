//! GI probe temporal update: hysteresis blending with change
//! detection, budgeted probe scheduling, Chebyshev visibility.
//! Ideas studied from O3DE Atom DiffuseProbeGrid (probe volume,
//! view/normal bias) and DDGI-style probe relighting; own code.

/// Blend factor for one probe update. Small change -> high
/// hysteresis (stable, no flicker); large change (light moved,
/// door opened) -> fast adaptation so GI does not lag visibly.
pub fn hysteresis_alpha(prev: [f32; 3], fresh: [f32; 3], base: f32) -> f32 {
    let base = base.clamp(0.02, 0.5);
    let delta = (0..3).map(|i| (fresh[i] - prev[i]).abs()).fold(0.0f32, f32::max);
    let scale = (prev.iter().sum::<f32>() / 3.0).abs().max(0.05);
    let rel = delta / scale;
    // rel 0 -> base; rel >= 2 -> 1.0 (snap).
    (base + (1.0 - base) * (rel / 2.0).clamp(0.0, 1.0)).clamp(base, 1.0)
}

pub fn blend_probe(prev: [f32; 3], fresh: [f32; 3], base: f32) -> [f32; 3] {
    let a = hysteresis_alpha(prev, fresh, base);
    [0, 1, 2].map(|i| prev[i] + (fresh[i] - prev[i]) * a)
}

/// Chebyshev upper-bound visibility from probe depth moments
/// (mean, mean^2): 1 when the shaded point is in front of the
/// mean occluder distance, smoothly less behind it. This is the
/// leak-reduction term probe GI needs at walls.
pub fn chebyshev_visibility(mean: f32, mean_sq: f32, dist: f32) -> f32 {
    if dist <= mean { return 1.0; }
    let var = (mean_sq - mean * mean).max(1e-4);
    let d = dist - mean;
    (var / (var + d * d)).clamp(0.0, 1.0)
}

/// Budgeted round-robin probe scheduler: each frame update at
/// most `budget` probes, prioritising stale + high-error probes,
/// so a large probe volume amortises over frames on mobile.
pub struct ProbeScheduler { pub last_update: Vec<u64>, pub error: Vec<f32> }
impl ProbeScheduler {
    pub fn new(count: usize) -> Self { Self { last_update: vec![0; count], error: vec![0.0; count] } }
    pub fn pick(&mut self, frame: u64, budget: usize) -> Vec<usize> {
        let mut idx: Vec<usize> = (0..self.last_update.len()).collect();
        idx.sort_by(|&a, &b| {
            let sa = (frame - self.last_update[a]) as f32 * (1.0 + self.error[a]);
            let sb = (frame - self.last_update[b]) as f32 * (1.0 + self.error[b]);
            sb.partial_cmp(&sa).unwrap()
        });
        let picked: Vec<usize> = idx.into_iter().take(budget).collect();
        for &i in &picked { self.last_update[i] = frame; }
        picked
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn stable_probe_keeps_hysteresis() {
        assert!(hysteresis_alpha([1.0;3],[1.01;3],0.05) < 0.1);
    }
    #[test] fn big_change_snaps() {
        assert!(hysteresis_alpha([0.1;3],[2.0;3],0.05) > 0.9);
        let b = blend_probe([0.0;3],[1.0;3],0.05);
        assert!(b[0] > 0.9);
    }
    #[test] fn chebyshev_front_and_behind() {
        assert_eq!(chebyshev_visibility(5.0, 25.1, 3.0), 1.0);
        assert!(chebyshev_visibility(5.0, 25.1, 10.0) < 0.01);
    }
    #[test] fn scheduler_respects_budget_and_staleness() {
        let mut s = ProbeScheduler::new(100);
        let p = s.pick(10, 8);
        assert_eq!(p.len(), 8);
        let p2 = s.pick(11, 8);
        assert!(p2.iter().all(|i| !p.contains(i)));
    }
}
