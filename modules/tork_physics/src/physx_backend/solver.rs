//! PhysX-style solver: temporal Gauss-Seidel — the step is split
//! into small substeps with a single sequential-impulse iteration
//! per substep, which converges better for stacks than many
//! iterations at full step size — with speculative contacts: pairs
//! within a small margin get a velocity constraint before they
//! penetrate, reducing tunnelling at speed. Sleep uses a counter
//! of consecutive slow steps.

use crate::impulse_core::{
    collect_contacts, positional_correction, solve_contact_velocity,
    Bodies, V,
};

const SUBSTEPS: u32 = 8;
const SPECULATIVE_MARGIN: f32 = 0.02;

pub fn step(bodies: &mut Bodies, gravity: V, dt: f32) {
    if dt <= 0.0 || !dt.is_finite() {
        return;
    }
    let h = dt / SUBSTEPS as f32;
    for _ in 0..SUBSTEPS {
        bodies.integrate(gravity, h, 0.0);
        // Speculative margin: constrain pairs about to touch.
        let mut contacts = collect_contacts(bodies, SPECULATIVE_MARGIN);
        for contact in &mut contacts {
            // Only constrain speculative (not yet penetrating)
            // contacts that are actually closing fast enough to
            // reach penetration this substep.
            if contact.penetration < 0.0
                && contact.pre_normal_velocity * h > contact.penetration
            {
                continue;
            }
            solve_contact_velocity(bodies, contact, 0.0);
        }
        for contact in &contacts {
            if contact.penetration > 0.0 {
                positional_correction(bodies, contact, 0.8, 0.001);
            }
        }
        let pairs: Vec<(usize, usize)> = contacts
            .iter()
            .filter(|c| c.penetration > -0.001)
            .map(|c| (c.a, c.b))
            .collect();
        bodies.update_sleep(&pairs, h, 0.08, 0.4, false);
    }
}
