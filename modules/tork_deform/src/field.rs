//! Deformation field: a world-space grid holding height offset and
//! surface darkening (mud/snow tracks, bullet holes, scorch marks).
//! This is the CPU reference implementation; the GPU path runs the
//! same stamp math in `shaders/deform_stamp.glsl` on a Godot
//! RenderingDevice storage image (render-target deformation), and
//! only the dirty rectangle is uploaded/downloaded per frame.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StampMode {
    /// Push surface down (mud/snow track, footprint).
    Depress,
    /// Raise surface (snow pile, dirt mound).
    Raise,
    /// Dent + darken (bullet hole, impact crater).
    Impact,
    /// Darken only (scorch, oil, wet patch).
    Paint,
}

#[derive(Clone, Copy, Debug)]
pub struct Stamp {
    pub x: f32,
    pub z: f32,
    pub radius: f32,
    /// Height change at centre in metres (sign from mode).
    pub depth: f32,
    /// Darkening 0..1 at centre.
    pub darken: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DirtyRect {
    pub min_x: usize,
    pub min_z: usize,
    pub max_x: usize,
    pub max_z: usize,
}

pub struct DeformField {
    pub width: usize,
    pub height: usize,
    /// World-space origin (min corner) and size in metres.
    pub origin_x: f32,
    pub origin_z: f32,
    pub world_w: f32,
    pub world_h: f32,
    /// Height offset per texel (metres, <= 0 for tracks).
    height_offset: Vec<f32>,
    /// Darkening per texel 0..1.
    darkening: Vec<f32>,
    dirty: Option<DirtyRect>,
    /// Clamp so repeated stamps cannot dig infinitely.
    pub max_depth: f32,
}

impl DeformField {
    pub fn new(width: usize, height: usize, origin_x: f32, origin_z: f32,
               world_w: f32, world_h: f32) -> Self {
        Self {
            width,
            height,
            origin_x,
            origin_z,
            world_w,
            world_h,
            height_offset: vec![0.0; width * height],
            darkening: vec![0.0; width * height],
            dirty: None,
            max_depth: 0.5,
        }
    }

    fn texel(&self, x: f32, z: f32) -> (f32, f32) {
        (
            (x - self.origin_x) / self.world_w * (self.width - 1) as f32,
            (z - self.origin_z) / self.world_h * (self.height - 1) as f32,
        )
    }

    /// Apply one circular stamp with smooth (cosine) falloff.
    pub fn stamp(&mut self, s: Stamp, mode: StampMode) {
        let (cx, cz) = self.texel(s.x, s.z);
        let rx = s.radius / self.world_w * self.width as f32;
        let rz = s.radius / self.world_h * self.height as f32;
        // Clamp in signed space first: a stamp far outside the field
        // must not wrap to a huge unsigned range.
        let (w, h) = (self.width as i64 - 1, self.height as i64 - 1);
        let x0i = ((cx - rx).floor() as i64).clamp(0, w);
        let x1i = ((cx + rx).ceil() as i64).clamp(0, w);
        let z0i = ((cz - rz).floor() as i64).clamp(0, h);
        let z1i = ((cz + rz).ceil() as i64).clamp(0, h);
        if cx + rx < 0.0 || cx - rx > w as f32 || cz + rz < 0.0 || cz - rz > h as f32
            || rx <= 0.0 {
            return;
        }
        let (x0, x1, z0, z1) = (x0i as usize, x1i as usize, z0i as usize, z1i as usize);
        let sign = match mode {
            StampMode::Depress | StampMode::Impact => -1.0,
            StampMode::Raise => 1.0,
            StampMode::Paint => 0.0,
        };
        for gz in z0..=z1 {
            for gx in x0..=x1 {
                let dx = (gx as f32 - cx) / rx;
                let dz = (gz as f32 - cz) / rz;
                let d2 = dx * dx + dz * dz;
                if d2 > 1.0 {
                    continue;
                }
                // Cosine falloff: 1 at centre, 0 at rim, smooth slope.
                let fall = 0.5 + 0.5 * (d2.sqrt() * std::f32::consts::PI).cos();
                let i = gz * self.width + gx;
                if sign != 0.0 {
                    let v = self.height_offset[i] + sign * s.depth * fall;
                    self.height_offset[i] = v.clamp(-self.max_depth, self.max_depth);
                }
                if s.darken > 0.0 || mode == StampMode::Impact {
                    let dk = if mode == StampMode::Impact && s.darken == 0.0 {
                        0.8
                    } else {
                        s.darken
                    };
                    self.darkening[i] = (self.darkening[i] + dk * fall).clamp(0.0, 1.0);
                }
            }
        }
        self.mark_dirty(x0, z0, x1, z1);
    }

    /// Stamp along a segment (wheel/foot track between two points).
    pub fn stamp_track(&mut self, x0: f32, z0: f32, x1: f32, z1: f32,
                       radius: f32, depth: f32, darken: f32) {
        let len = ((x1 - x0).powi(2) + (z1 - z0).powi(2)).sqrt();
        let steps = ((len / (radius * 0.5)).ceil() as usize).max(1);
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            self.stamp(
                Stamp { x: x0 + (x1 - x0) * t, z: z0 + (z1 - z0) * t,
                        radius, depth, darken },
                StampMode::Depress,
            );
        }
    }

    /// Bullet/impact hole: small deep dent with dark centre.
    pub fn stamp_bullet(&mut self, x: f32, z: f32, radius: f32) {
        self.stamp(Stamp { x, z, radius, depth: radius * 0.6, darken: 0.9 },
                   StampMode::Impact);
    }

    /// Recovery: tracks slowly refill (snow) / fade. rate per second.
    pub fn recover(&mut self, dt: f32, rate: f32) {
        let k = (1.0 - rate * dt).clamp(0.0, 1.0);
        for v in &mut self.height_offset {
            *v *= k;
        }
        for v in &mut self.darkening {
            *v *= k;
        }
        self.dirty = Some(DirtyRect { min_x: 0, min_z: 0,
                                      max_x: self.width - 1, max_z: self.height - 1 });
    }

    pub fn reset(&mut self) {
        self.height_offset.iter_mut().for_each(|v| *v = 0.0);
        self.darkening.iter_mut().for_each(|v| *v = 0.0);
        self.dirty = Some(DirtyRect { min_x: 0, min_z: 0,
                                      max_x: self.width - 1, max_z: self.height - 1 });
    }

    fn sample(&self, data: &[f32], x: f32, z: f32) -> f32 {
        let (fx, fz) = self.texel(x, z);
        let fx = fx.clamp(0.0, (self.width - 1) as f32);
        let fz = fz.clamp(0.0, (self.height - 1) as f32);
        let (x0, z0) = (fx.floor() as usize, fz.floor() as usize);
        let (x1, z1) = ((x0 + 1).min(self.width - 1), (z0 + 1).min(self.height - 1));
        let (tx, tz) = (fx - x0 as f32, fz - z0 as f32);
        let a = data[z0 * self.width + x0] * (1.0 - tx) + data[z0 * self.width + x1] * tx;
        let b = data[z1 * self.width + x0] * (1.0 - tx) + data[z1 * self.width + x1] * tx;
        a * (1.0 - tz) + b * tz
    }

    /// Bilinear height offset at a world position (for physics/feet).
    pub fn sample_height(&self, x: f32, z: f32) -> f32 {
        self.sample(&self.height_offset, x, z)
    }
    pub fn sample_darkening(&self, x: f32, z: f32) -> f32 {
        self.sample(&self.darkening, x, z)
    }

    fn mark_dirty(&mut self, x0: usize, z0: usize, x1: usize, z1: usize) {
        self.dirty = Some(match self.dirty {
            None => DirtyRect { min_x: x0, min_z: z0, max_x: x1, max_z: z1 },
            Some(d) => DirtyRect {
                min_x: d.min_x.min(x0),
                min_z: d.min_z.min(z0),
                max_x: d.max_x.max(x1),
                max_z: d.max_z.max(z1),
            },
        });
    }

    /// Take (and clear) the dirty rectangle for GPU upload.
    pub fn take_dirty(&mut self) -> Option<DirtyRect> {
        self.dirty.take()
    }

    /// Interleaved RG float data (height, darkening) for texture upload.
    pub fn export_rg_f32(&self) -> Vec<f32> {
        let mut out = Vec::with_capacity(self.width * self.height * 2);
        for i in 0..self.width * self.height {
            out.push(self.height_offset[i]);
            out.push(self.darkening[i]);
        }
        out
    }
}
