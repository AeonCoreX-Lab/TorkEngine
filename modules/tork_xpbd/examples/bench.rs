use std::time::Instant;
use tork_xpbd::builders::*;
use tork_xpbd::{SolverSettings, Vec3, XpbdWorld};

fn bench(name: &str, mut w: XpbdWorld) {
    for _ in 0..30 {
        w.step(1.0 / 60.0);
    }
    let t = Instant::now();
    let steps = 300;
    for _ in 0..steps {
        w.step(1.0 / 60.0);
    }
    let ms = t.elapsed().as_secs_f64() * 1000.0 / steps as f64;
    println!("{name}: {} particles, {} constraints, {ms:.3} ms/step, max_err {:.4}",
             w.particles.len(), w.constraints.len(), w.max_constraint_error());
}

fn main() {
    let mut w = XpbdWorld::new(SolverSettings::default());
    let ids = rope(&mut w, Vec3::new(0.0, 5.0, 0.0), Vec3::new(1.0, 0.0, 0.0),
                   200, 0.1, 0.1, COMPLIANCE_ROPE);
    w.pin(ids[0]);
    bench("rope200", w);

    let mut w = XpbdWorld::new(SolverSettings::default());
    flag(&mut w, Vec3::new(0.0, 6.0, 0.0), 32, 32, 0.15, 0.05, COMPLIANCE_CLOTH);
    bench("flag32x32", w);

    let mut settings = SolverSettings::default();
    settings.ground_y = Some(0.0);
    let mut w = XpbdWorld::new(settings);
    soft_body_box(&mut w, Vec3::new(0.0, 2.0, 0.0), 6, 6, 6, 0.2, 0.2, COMPLIANCE_SOFT);
    bench("softbox6^3", w);
}
