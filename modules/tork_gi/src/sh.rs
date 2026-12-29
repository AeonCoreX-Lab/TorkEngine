//! Second-order (L2, 9-coefficient) real spherical harmonics for
//! the Brixelizer-style irradiance cache.
//!
//! Screen probes store incoming radiance on an octahedral grid
//! (`octa`); projecting that grid onto L2 SH gives a compact,
//! directionally smooth record that can be stored per SDF brick,
//! propagated to neighbouring bricks, temporally blended, and
//! finally convolved with the cosine lobe at resolve time. This
//! is the irradiance-cache representation FidelityFX Brixelizer
//! GI documents (screen probes projected to 2nd-order SH stored
//! at each valid brick, diffuse resolved by projecting the SH
//! probe onto the G-buffer normal); the basis, projection and
//! convolution here are the standard published ones
//! (Ramamoorthi & Hanrahan, SIGGRAPH 2001), implemented in this
//! module's own form — no external code.
//!
//! Coefficient order (real SH, `Y_l^m`):
//! `[Y00, Y1-1(y), Y10(z), Y11(x), Y2-2(xy), Y2-1(yz),
//!   Y20(3z^2-1), Y21(xz), Y22(x^2-y^2)]`
//!
//! Projection integrates the octahedral texels with 2x2
//! sub-samples per texel, each weighted `4*pi / (res^2 * 4)`.
//! The weights sum to exactly `4*pi`, so a constant radiance
//! field projects to `coeff[0] = L * sqrt(4*pi)` and evaluates
//! back to exactly `L` in radiance and `pi * L` in irradiance —
//! the identities the tests assert. The GPU projection shader
//! (`gpu/shaders/gi_brixel_probe_project.glsl`) uses the same
//! sub-sampling and weights, so CPU and GPU agree by
//! construction rather than by approximation.

use crate::math::Vec2;
use crate::math::Vec3;
use crate::octa::octa_decode;

/// Coefficients in an L2 SH record.
pub const SH_COEFFS: usize = 9;

/// Cosine-lobe convolution factors per band (Ramamoorthi &
/// Hanrahan 2001): `A0 = pi`, `A1 = 2*pi/3`, `A2 = pi/4`.
const COSINE_FACTORS: [f32; SH_COEFFS] = [
    std::f32::consts::PI,
    2.0 * std::f32::consts::PI / 3.0,
    2.0 * std::f32::consts::PI / 3.0,
    2.0 * std::f32::consts::PI / 3.0,
    std::f32::consts::PI / 4.0,
    std::f32::consts::PI / 4.0,
    std::f32::consts::PI / 4.0,
    std::f32::consts::PI / 4.0,
    std::f32::consts::PI / 4.0,
];

/// Real L2 spherical-harmonic basis evaluated at a unit
/// direction (the direction is normalised defensively; the zero
/// vector evaluates as +Z, matching `octa_encode`'s convention).
pub fn sh_basis(dir: Vec3) -> [f32; SH_COEFFS] {
    let d = if dir.length() > 1e-12 {
        dir.normalized()
    } else {
        Vec3::new(0.0, 0.0, 1.0)
    };
    let (x, y, z) = (d.x, d.y, d.z);
    [
        0.282_094_8,
        0.488_602_5 * y,
        0.488_602_5 * z,
        0.488_602_5 * x,
        1.092_548_4 * x * y,
        1.092_548_4 * y * z,
        0.315_391_6 * (3.0 * z * z - 1.0),
        1.092_548_4 * x * z,
        0.546_274_2 * (x * x - y * y),
    ]
}

/// One L2 SH record: nine RGB coefficients.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ShCoeffs {
    pub coeffs: [Vec3; SH_COEFFS],
}

impl ShCoeffs {
    pub const ZERO: Self = Self {
        coeffs: [Vec3::ZERO; SH_COEFFS],
    };

    /// SH record of a constant radiance field `l` in every
    /// direction.
    pub fn constant(l: Vec3) -> Self {
        let mut out = Self::ZERO;
        // coeff0 = integral of L * Y00 over the sphere
        //        = L * 0.2820948 * 4*pi = L * sqrt(4*pi).
        out.coeffs[0] = l * (4.0 * std::f32::consts::PI).sqrt();
        out
    }

    pub fn is_finite(&self) -> bool {
        self.coeffs
            .iter()
            .all(|c| c.x.is_finite() && c.y.is_finite() && c.z.is_finite())
    }

    pub fn plus(self, other: Self) -> Self {
        let mut out = Self::ZERO;
        for i in 0..SH_COEFFS {
            out.coeffs[i] = self.coeffs[i] + other.coeffs[i];
        }
        out
    }

    pub fn scale(self, s: f32) -> Self {
        let mut out = Self::ZERO;
        for i in 0..SH_COEFFS {
            out.coeffs[i] = self.coeffs[i] * s;
        }
        out
    }

    /// `self + (other - self) * t`, coefficient-wise.
    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        self.scale(1.0 - t).plus(other.scale(t))
    }

    /// Accumulate one directional sample: `coeff += L * Y(dir) *
    /// solid_angle`. Non-finite radiance is ignored so a bad
    /// sample can never poison a cache record.
    pub fn accumulate(&mut self, dir: Vec3, radiance: Vec3, solid_angle: f32) {
        if !(radiance.x.is_finite() && radiance.y.is_finite() && radiance.z.is_finite())
            || !solid_angle.is_finite()
            || solid_angle <= 0.0
        {
            return;
        }
        let basis = sh_basis(dir);
        let l = radiance.clamp_min(0.0);
        for i in 0..SH_COEFFS {
            self.coeffs[i] = self.coeffs[i] + l * (basis[i] * solid_angle);
        }
    }

    /// Project an octahedral radiance grid (`res * res` texels,
    /// row-major, `octa` order) onto L2 SH with 2x2 sub-sampling
    /// per texel. A wrong-length slice projects as zero rather
    /// than panicking — callers validate sizes upstream.
    pub fn project_octa(radiance: &[Vec3], res: usize) -> Self {
        let mut out = Self::ZERO;
        if res == 0 || radiance.len() != res * res {
            return out;
        }
        const SUB: usize = 2;
        let weight = 4.0 * std::f32::consts::PI / (res * res * SUB * SUB) as f32;
        for j in 0..res {
            for i in 0..res {
                let l = radiance[j * res + i];
                for sj in 0..SUB {
                    for si in 0..SUB {
                        let e = Vec2::new(
                            -1.0 + (i * SUB + si) as f32 * 2.0 / (res * SUB) as f32
                                + 1.0 / (res * SUB) as f32,
                            -1.0 + (j * SUB + sj) as f32 * 2.0 / (res * SUB) as f32
                                + 1.0 / (res * SUB) as f32,
                        );
                        out.accumulate(octa_decode(e), l, weight);
                    }
                }
            }
        }
        out
    }

    /// Reconstruct radiance in `dir`. L2 truncation can ring
    /// slightly negative opposite a bright lobe; the result is
    /// clamped at zero, as every consumer wants light, not
    /// ringing.
    pub fn evaluate_radiance(&self, dir: Vec3) -> Vec3 {
        let basis = sh_basis(dir);
        let mut sum = Vec3::ZERO;
        for i in 0..SH_COEFFS {
            sum = sum + self.coeffs[i] * basis[i];
        }
        sum.clamp_min(0.0)
    }

    /// Cosine-convolved irradiance for a surface with `normal`:
    /// `E(n) = sum_l A_l * coeff_l * Y_l(n)`. Exact `pi * L`
    /// for a constant field. Clamped at zero (ringing).
    pub fn evaluate_irradiance(&self, normal: Vec3) -> Vec3 {
        let basis = sh_basis(normal);
        let mut sum = Vec3::ZERO;
        for i in 0..SH_COEFFS {
            sum = sum + self.coeffs[i] * (COSINE_FACTORS[i] * basis[i]);
        }
        sum.clamp_min(0.0)
    }

    /// Mean radiance over the sphere (`coeff0 / sqrt(4*pi)`):
    /// the DC term, useful for stats and convergence checks.
    pub fn mean_radiance(&self) -> Vec3 {
        self.coeffs[0] * (1.0 / (4.0 * std::f32::consts::PI).sqrt())
    }
}
