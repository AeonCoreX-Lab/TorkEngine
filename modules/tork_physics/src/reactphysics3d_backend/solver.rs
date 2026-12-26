//! ReactPhysics3D-style solver: sequential impulses with warm
//! starting — accumulated normal/tangent impulses are cached per
//! body pair and re-applied at the start of the next step, so
//! resting stacks start near-converged — plus a Baumgarte bias
//! velocity proportional to penetration, with a light positional
//! pass so resting penetration stays small.

use crate::impulse_core::{
    add, collect_contacts, positional_correction, scale,
    solve_contact_velocity, Bodies, V,
};

const ITERATIONS: u32 = 8;

/// Warm-start cache: accumulated (normal, tangent) impulse per
/// body-slot pair from the previous step.
pub type WarmStartCache =
    std::collections::HashMap<(usize, usize), (f32, crate::impulse_core::V)>;

pub fn step(bodies: &mut Bodies, cache: &mut WarmStartCache, gravity: V, dt: f32) {
    if dt <= 0.0 || !dt.is_finite() {
        return;
    }
    bodies.integrate(gravity, dt, 0.0);
    let mut contacts = collect_contacts(bodies, 0.0);
    // Warm start: seed accumulated impulses from last step's
    // cache and apply them before iterating.
    for contact in &mut contacts {
        if let Some(&(jn, jt)) = cache.get(&(contact.a, contact.b)) {
            contact.accumulated_normal = jn;
            contact.accumulated_tangent = jt;
            let impulse = add(scale(contact.normal, jn), jt);
            bodies.apply_pair_impulse(contact.a, contact.b, impulse);
        }
    }
    for _ in 0..ITERATIONS {
        for contact in &mut contacts {
            // Baumgarte bias: separate at a rate proportional to
            // penetration beyond slop, capped for stability.
            let bias = (0.1 / dt * (contact.penetration - 0.005).max(0.0))
                .min(2.0);
            solve_contact_velocity(bodies, contact, bias);
        }
    }
    // Light positional pass so penetration (and therefore the
    // bias velocity) stays small at rest.
    for contact in &contacts {
        positional_correction(bodies, contact, 0.5, 0.005);
    }
    // Refresh the warm-start cache for the next step.
    cache.clear();
    for contact in &contacts {
        cache.insert(
            (contact.a, contact.b),
            (contact.accumulated_normal, contact.accumulated_tangent),
        );
    }
    let pairs: Vec<(usize, usize)> =
        contacts.iter().map(|c| (c.a, c.b)).collect();
    bodies.update_sleep(&pairs, dt, 0.1, 0.6, false);
}
