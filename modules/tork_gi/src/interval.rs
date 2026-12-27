//! Radiance intervals and their merging algebra.
//!
//! A radiance interval (Sannikov, "Radiance Cascades", 2023) is the
//! light gathered along one ray segment `[a, b]` together with the
//! segment's transmittance: how much of whatever lies beyond `b`
//! still gets through. Merging a near interval with the far interval
//! behind it is the radiative-transfer composition
//!
//! ```text
//! L = L_near + T_near * L_far
//! T = T_near * T_far
//! ```
//!
//! This composition is associative, which is what makes top-down
//! cascade merging well-defined regardless of grouping: a cascade
//! level stores intervals over its own distance band, merges in the
//! already-merged interval of the level above, and hands down an
//! interval covering everything from its band start to the farthest
//! reach (or the background). An opaque surface hit gives `T = 0`,
//! empty space `T = 1`; partial transmittance is representable for
//! future translucent occluders even though today's scene tracing
//! only produces 0/1.
//!
//! Own implementation from the published method; no external code.

use crate::math::Vec3;

/// Radiance gathered over one ray interval plus the transmittance
/// through it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RayInterval {
    pub radiance: Vec3,
    /// 1 = fully transparent (empty interval), 0 = opaque hit.
    pub transmittance: f32,
}

impl RayInterval {
    /// Empty interval: no light gathered, everything passes.
    pub const EMPTY: Self = Self {
        radiance: Vec3::ZERO,
        transmittance: 1.0,
    };

    /// Opaque surface with outgoing radiance `radiance`.
    pub fn opaque(radiance: Vec3) -> Self {
        Self {
            radiance,
            transmittance: 0.0,
        }
    }

    /// Background / far field: radiance arriving from beyond the
    /// farthest cascade interval. Opaque by definition — nothing
    /// lies behind it.
    pub fn background(radiance: Vec3) -> Self {
        Self::opaque(radiance)
    }

    /// Merge `far` (the interval behind this one) into `self`.
    /// Associative: `(a.merge(b)).merge(c) == a.merge(b.merge(c))`
    /// up to float rounding.
    pub fn merge(self, far: Self) -> Self {
        Self {
            radiance: self.radiance + far.radiance * self.transmittance,
            transmittance: self.transmittance * far.transmittance,
        }
    }

    /// Weighted average of intervals (spatial/angular interpolation
    /// of neighbouring probes before merging). Weights are expected
    /// to sum to 1; transmittance averages with the same weights,
    /// which is the standard cascade-merge approximation — it is
    /// exactly the step the trilinear fix (see `cascade3`) exists to
    /// make less lossy, by merging per-neighbour before averaging.
    pub fn weighted_average(items: &[(Self, f32)]) -> Self {
        let mut radiance = Vec3::ZERO;
        let mut transmittance = 0.0f32;
        for (item, w) in items {
            radiance = radiance + item.radiance * *w;
            transmittance += item.transmittance * *w;
        }
        Self {
            radiance,
            transmittance,
        }
    }
}

/// How a cascade level merges with the level above it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MergeMode {
    /// Trace each ray straight along its direction over the level's
    /// interval, then merge with the upper level sampled trilinearly
    /// in space (exact octahedral children averaged in angle). The
    /// merged path has a sideways kink where the bands join — the
    /// upper probes sit up to one upper spacing away — which shows
    /// as ringing / light leak around thin occluders.
    #[default]
    Plain,
    /// The 3D analogue of the bilinear fix (Osborne & Sannikov,
    /// 2024, Appendix A): for each of the 8 surrounding upper
    /// probes, trace a slanted segment from this ray's interval
    /// start to that probe's interval start, merge that segment
    /// with that probe's child directions, and only then average
    /// the 8 results with trilinear weights. Merged rays are
    /// continuous (no kink, no averaged transmittance across
    /// neighbours), at 8x the interval traces of `Plain` on every
    /// level except the top.
    TrilinearFix,
}
