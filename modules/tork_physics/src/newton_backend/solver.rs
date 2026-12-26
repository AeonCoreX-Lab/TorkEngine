//! Newton-style solver: substeps with many sequential-impulse
//! iterations each (Newton emphasises solver exactness for
//! stacks/joints), split-impulse positional correction, and
//! island-aware sleep — a body deactivates only when every
//! dynamic body it touches is also slow or asleep.

use crate::impulse_core::{
    collect_contacts, positional_correction, solve_contact_velocity,
    Bodies, V,
};

const SUBSTEPS: u32 = 2;
const ITERATIONS: u32 = 12;

pub fn step(bodies: &mut Bodies, gravity: V, dt: f32) {
    if dt <= 0.0 || !dt.is_finite() {
        return;
    }
    let h = dt / SUBSTEPS as f32;
    for _ in 0..SUBSTEPS {
        bodies.integrate(gravity, h, 0.0);
        let mut contacts = collect_contacts(bodies, 0.0);
        for _ in 0..ITERATIONS {
            for contact in &mut contacts {
                solve_contact_velocity(bodies, contact, 0.0);
            }
        }
        for _ in 0..2 {
            let fresh = collect_contacts(bodies, 0.0);
            for contact in &fresh {
                positional_correction(bodies, contact, 0.9, 0.002);
            }
        }
        let pairs: Vec<(usize, usize)> =
            contacts.iter().map(|c| (c.a, c.b)).collect();
        bodies.update_sleep(&pairs, h, 0.06, 0.5, true);
    }
}
