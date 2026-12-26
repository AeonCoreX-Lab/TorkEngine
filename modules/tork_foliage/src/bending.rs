//! Foliage bending: interactor positions (player, creatures,
//! projectiles) become a displacement field the grass vertex shader
//! samples. CPU reference implementation; the buffer layout mirrors
//! what would be uploaded as a storage buffer / texture.
//!
//! Each interactor pushes foliage away radially with a smooth
//! falloff, plus a velocity trail term. Samples decay back to rest
//! over time (spring recovery) so trampled grass stands back up.

#[derive(Clone, Copy, Debug)]
pub struct Interactor {
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    /// Influence radius in metres.
    pub radius: f32,
    /// Peak displacement in metres.
    pub strength: f32,
}

impl Interactor {
    pub fn new(pos: [f32; 3], radius: f32, strength: f32) -> Self {
        Self { pos, vel: [0.0; 3], radius: radius.max(0.01), strength }
    }
}

/// Displacement at a ground point from one interactor.
/// Returns (dx, dz, flatten) where flatten in [0,1] scales blade
/// height in the shader.
pub fn displacement_at(point: [f32; 3], it: &Interactor) -> [f32; 3] {
    let dx = point[0] - it.pos[0];
    let dz = point[2] - it.pos[2];
    let dist = (dx * dx + dz * dz).sqrt();
    if dist >= it.radius {
        return [0.0; 3];
    }
    // Smooth falloff: 1 at centre, 0 at radius, zero slope at both.
    let t = 1.0 - dist / it.radius;
    let falloff = t * t * (3.0 - 2.0 * t);
    // Direction: away from interactor; at the exact centre fall back
    // to the interactor's velocity direction (or +X).
    let (mut nx, mut nz) = if dist > 1e-4 {
        (dx / dist, dz / dist)
    } else {
        let v = (it.vel[0] * it.vel[0] + it.vel[2] * it.vel[2]).sqrt();
        if v > 1e-4 {
            (it.vel[0] / v, it.vel[2] / v)
        } else {
            (1.0, 0.0)
        }
    };
    // Velocity trail: moving interactors also drag foliage along.
    let speed = (it.vel[0] * it.vel[0] + it.vel[2] * it.vel[2]).sqrt();
    if speed > 1e-4 {
        let drag = (speed * 0.15).min(0.6);
        nx += it.vel[0] / speed * drag;
        nz += it.vel[2] / speed * drag;
    }
    let mag = falloff * it.strength;
    [nx * mag, nz * mag, falloff]
}

/// A grid of displacement samples over a ground region, with
/// temporal recovery. This is the buffer handed to the shader.
#[derive(Clone, Debug)]
pub struct BendingField {
    pub origin: [f32; 2],
    pub cell_size: f32,
    pub width: usize,
    pub height: usize,
    /// Per-cell [dx, dz, flatten].
    pub samples: Vec<[f32; 3]>,
    /// Seconds for a fully bent cell to recover to ~37% (1/e).
    pub recovery_tau: f32,
}

impl BendingField {
    pub fn new(origin: [f32; 2], cell_size: f32, width: usize, height: usize) -> Self {
        Self {
            origin,
            cell_size: cell_size.max(0.01),
            width,
            height,
            samples: vec![[0.0; 3]; width * height],
            recovery_tau: 1.2,
        }
    }

    pub fn cell_center(&self, x: usize, z: usize) -> [f32; 3] {
        [
            self.origin[0] + (x as f32 + 0.5) * self.cell_size,
            0.0,
            self.origin[1] + (z as f32 + 0.5) * self.cell_size,
        ]
    }

    /// Decay existing bend toward rest, then stamp interactors.
    /// Stamping takes the max-magnitude contribution per cell so a
    /// weak interactor never cancels a strong one.
    pub fn update(&mut self, interactors: &[Interactor], dt: f32) {
        let decay = (-dt.max(0.0) / self.recovery_tau.max(0.01)).exp();
        for s in &mut self.samples {
            s[0] *= decay;
            s[1] *= decay;
            s[2] *= decay;
        }
        for it in interactors {
            // Cell range overlapped by the interactor radius.
            let min_x = ((it.pos[0] - it.radius - self.origin[0]) / self.cell_size).floor() as i64;
            let max_x = ((it.pos[0] + it.radius - self.origin[0]) / self.cell_size).floor() as i64;
            let min_z = ((it.pos[2] - it.radius - self.origin[1]) / self.cell_size).floor() as i64;
            let max_z = ((it.pos[2] + it.radius - self.origin[1]) / self.cell_size).floor() as i64;
            for cz in min_z.max(0)..=max_z.min(self.height as i64 - 1) {
                for cx in min_x.max(0)..=max_x.min(self.width as i64 - 1) {
                    let center = self.cell_center(cx as usize, cz as usize);
                    let d = displacement_at(center, it);
                    let idx = cz as usize * self.width + cx as usize;
                    let cur = self.samples[idx];
                    if d[0] * d[0] + d[1] * d[1] >= cur[0] * cur[0] + cur[1] * cur[1] {
                        self.samples[idx] = [d[0], d[1], d[2].max(cur[2])];
                    } else if d[2] > cur[2] {
                        self.samples[idx][2] = d[2];
                    }
                }
            }
        }
    }

    /// Bilinear sample for arbitrary world points (shader parity).
    pub fn sample(&self, world: [f32; 3]) -> [f32; 3] {
        if self.width == 0 || self.height == 0 {
            return [0.0; 3];
        }
        let gx = ((world[0] - self.origin[0]) / self.cell_size - 0.5).clamp(0.0, (self.width - 1) as f32);
        let gz = ((world[2] - self.origin[1]) / self.cell_size - 0.5).clamp(0.0, (self.height - 1) as f32);
        let x0 = gx.floor() as usize;
        let z0 = gz.floor() as usize;
        let x1 = (x0 + 1).min(self.width - 1);
        let z1 = (z0 + 1).min(self.height - 1);
        let fx = gx - x0 as f32;
        let fz = gz - z0 as f32;
        let mut out = [0.0; 3];
        for k in 0..3 {
            let a = self.samples[z0 * self.width + x0][k];
            let b = self.samples[z0 * self.width + x1][k];
            let c = self.samples[z1 * self.width + x0][k];
            let d = self.samples[z1 * self.width + x1][k];
            out[k] = (a * (1.0 - fx) + b * fx) * (1.0 - fz) + (c * (1.0 - fx) + d * fx) * fz;
        }
        out
    }

    pub fn max_flatten(&self) -> f32 {
        self.samples.iter().map(|s| s[2]).fold(0.0, f32::max)
    }
}
