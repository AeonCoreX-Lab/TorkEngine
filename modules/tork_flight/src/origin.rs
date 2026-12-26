//! Floating origin: f64 world coordinates, f32 local frame.
//!
//! At planetary scale an f32 position has metre-to-kilometre
//! quantisation far from the origin. The fix used here: keep the
//! authoritative world position in f64, render/simulate locally in
//! f32 relative to an origin that rebases (snapped to a coarse grid
//! so rebases are infrequent and exact) whenever the focus point
//! strays beyond a threshold.

/// Snap grid for the origin, metres. A power of two so snapped
/// origins are exactly representable in both f64 and f32.
pub const SNAP_GRID_M: f64 = 1024.0;

#[derive(Clone, Copy, Debug)]
pub struct FloatingOrigin {
    origin: [f64; 3],
    /// Rebase when the focus is farther than this from the origin
    /// on any axis, metres.
    pub rebase_threshold_m: f64,
}

impl FloatingOrigin {
    pub fn new(rebase_threshold_m: f64) -> FloatingOrigin {
        FloatingOrigin {
            origin: [0.0; 3],
            rebase_threshold_m,
        }
    }

    pub fn origin(&self) -> [f64; 3] {
        self.origin
    }

    /// World (f64) -> local (f32) relative to the current origin.
    pub fn to_local(&self, world: [f64; 3]) -> [f32; 3] {
        [
            (world[0] - self.origin[0]) as f32,
            (world[1] - self.origin[1]) as f32,
            (world[2] - self.origin[2]) as f32,
        ]
    }

    /// Local (f32) -> world (f64).
    pub fn to_world(&self, local: [f32; 3]) -> [f64; 3] {
        [
            local[0] as f64 + self.origin[0],
            local[1] as f64 + self.origin[1],
            local[2] as f64 + self.origin[2],
        ]
    }

    pub fn needs_rebase(&self, focus_world: [f64; 3]) -> bool {
        (0..3).any(|i| (focus_world[i] - self.origin[i]).abs() > self.rebase_threshold_m)
    }

    /// Move the origin to the snapped focus position. Returns the
    /// shift that was applied to the origin; every local coordinate
    /// must be reduced by this shift (converted to f32) to stay in
    /// the same world place.
    pub fn rebase(&mut self, focus_world: [f64; 3]) -> [f64; 3] {
        let mut shift = [0.0; 3];
        for i in 0..3 {
            let snapped = (focus_world[i] / SNAP_GRID_M).round() * SNAP_GRID_M;
            shift[i] = snapped - self.origin[i];
            self.origin[i] = snapped;
        }
        shift
    }

    /// Rebase only if needed; returns the shift, or `None` if the
    /// focus is still close enough to the current origin.
    pub fn rebase_if_needed(&mut self, focus_world: [f64; 3]) -> Option<[f64; 3]> {
        if self.needs_rebase(focus_world) {
            Some(self.rebase(focus_world))
        } else {
            None
        }
    }
}
