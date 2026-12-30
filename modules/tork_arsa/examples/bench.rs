use std::time::Instant;
use tork_arsa::*;
fn main() {
    for n in [1usize, 4, 16] {
        let mut chars: Vec<_> = (0..n).map(|i| ArsaCharacter::new(BodyProfile::default(), ArsaConfig::default(), Vec3::new(i as f32, 0.0, 0.0))).collect();
        for c in &mut chars { c.apply_impulse(Bone::Chest, Vec3::new(40.0, 0.0, 30.0)); }
        let t = Instant::now();
        for _ in 0..600 { for c in &mut chars { c.step(1.0/60.0); } }
        let ms = t.elapsed().as_secs_f64() * 1000.0 / 600.0;
        println!("{n} characters: {ms:.3} ms per 60Hz step ({:.3} ms/character)", ms / n as f64);
    }
}
