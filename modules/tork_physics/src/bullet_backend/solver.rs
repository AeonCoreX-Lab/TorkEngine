//! Bullet-style solver: one step, sequential impulses over the
//! contact set (normal + Coulomb friction, accumulated clamping),
//! then split-impulse positional correction so penetration is
//! removed without inventing velocity. Slow bodies in contact
//! deactivate (sleep) after a short timer.

use crate::impulse_core::{
    collect_contacts, positional_correction, solve_contact_velocity,
    Bodies, V,
};

const ITERATIONS: u32 = 10;

pub fn step(bodies: &mut Bodies, gravity: V, dt: f32) {
    if dt <= 0.0 || !dt.is_finite() {
        return;
    }
    bodies.integrate(gravity, dt, 0.01);
    let mut contacts = collect_contacts(bodies, 0.0);
    for _ in 0..ITERATIONS {
        for contact in &mut contacts {
            solve_contact_velocity(bodies, contact, 0.0);
        }
    }
    // Split impulse: positions only, a few passes for stacks.
    // Contacts are re-collected per pass so penetration values
    // are fresh (re-applying a stale penetration over-corrects).
    for _ in 0..3 {
        let fresh = collect_contacts(bodies, 0.0);
        for contact in &fresh {
            positional_correction(bodies, contact, 0.8, 0.005);
        }
    }
    let pairs: Vec<(usize, usize)> =
        contacts.iter().map(|c| (c.a, c.b)).collect();
    bodies.update_sleep(&pairs, dt, 0.08, 0.5, false);
}
