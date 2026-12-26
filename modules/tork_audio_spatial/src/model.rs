//! The pure-Rust spatial model: distance attenuation, equal-power
//! azimuth panning with head shadow, rear/elevation shaping,
//! occlusion gain + muffling, 3-band air absorption, interaural
//! time difference (ITD) and doppler factor.
//!
//! This is an "HRTF-ish" approximation, not a measured HRTF: no
//! pinna spectral cues, no convolution, no reverb/reflections, no
//! geometry raycast (occlusion is an input, computed by the caller
//! or by Steam Audio's simulator when that backend is enabled).
//! It exists so spatial audio works and is testable everywhere,
//! including platforms where the native library is not built.

use crate::math::{clamp, Vec3};

/// Speed of sound used for ITD/doppler, m/s (20 °C air).
pub const SPEED_OF_SOUND: f32 = 343.0;
/// Effective head radius for the ITD approximation, metres.
pub const HEAD_RADIUS: f32 = 0.0875;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Listener {
    pub position: Vec3,
    /// Unit forward vector (direction the listener faces).
    pub forward: Vec3,
    /// Unit up vector.
    pub up: Vec3,
    /// Velocity in m/s, for doppler.
    pub velocity: Vec3,
}

impl Default for Listener {
    fn default() -> Self {
        Listener {
            position: Vec3::ZERO,
            forward: Vec3::NEG_Z,
            up: Vec3::Y,
            velocity: Vec3::ZERO,
        }
    }
}

impl Listener {
    /// Orthonormal basis (right, up, forward). Degenerate input
    /// (parallel forward/up, zero vectors) falls back to defaults
    /// instead of producing NaNs.
    pub fn basis(&self) -> (Vec3, Vec3, Vec3) {
        let mut fwd = self.forward.normalized();
        if fwd == Vec3::ZERO {
            fwd = Vec3::NEG_Z;
        }
        let mut right = fwd.cross(self.up).normalized();
        if right == Vec3::ZERO {
            // forward parallel to up: pick any perpendicular.
            right = fwd.cross(Vec3::X).normalized();
            if right == Vec3::ZERO {
                right = Vec3::X;
            }
        }
        let up = right.cross(fwd).normalized();
        (right, up, fwd)
    }
}

/// Per-source spatial parameters (authored / gameplay values).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Source {
    pub position: Vec3,
    /// Velocity in m/s, for doppler.
    pub velocity: Vec3,
    /// Linear source gain before spatialization.
    pub gain: f32,
    /// Distance at/below which attenuation is 1.0 (metres, > 0).
    pub min_distance: f32,
    /// Distance at which the source becomes inaudible; the last
    /// 20% of the range fades smoothly to zero. `<= 0` = no cutoff.
    pub max_distance: f32,
    /// Attenuation exponent: 1.0 = physical inverse distance,
    /// 0.0 = no distance attenuation, 2.0 = falls off twice as fast.
    pub rolloff: f32,
    /// 0 = fully audible line of sight, 1 = fully occluded.
    /// Computed by the caller (raycast/volume) or Steam Audio.
    pub occlusion: f32,
    /// Direction the source radiates toward (unit). Only used when
    /// `directivity` > 0.
    pub forward: Vec3,
    /// 0 = omnidirectional, 1 = cardioid-like dipole pattern.
    pub directivity: f32,
    /// Air-absorption strength multiplier (1.0 = default model).
    pub air_absorption: f32,
}

impl Default for Source {
    fn default() -> Self {
        Source {
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
            gain: 1.0,
            min_distance: 1.0,
            max_distance: 0.0,
            rolloff: 1.0,
            occlusion: 0.0,
            forward: Vec3::NEG_Z,
            directivity: 0.0,
            air_absorption: 1.0,
        }
    }
}

/// Result of spatializing one source for one listener.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpatialGain {
    /// Final left/right linear gains (distance, pan, head shadow,
    /// occlusion, directivity and source gain all folded in).
    pub left: f32,
    pub right: f32,
    /// Distance-only attenuation factor (before pan/occlusion).
    pub distance_gain: f32,
    /// Distance listener→source, metres.
    pub distance: f32,
    /// Azimuth in radians: 0 ahead, +π/2 hard right, ±π behind.
    pub azimuth: f32,
    /// Elevation in radians: +π/2 directly above.
    pub elevation: f32,
    /// Unit direction to the source in listener space
    /// (x right, y up, z *behind* — so ahead is -z, matching the
    /// engine convention). This is the direction a binaural
    /// backend (Steam Audio) wants.
    pub direction: Vec3,
    /// 3-band air-absorption gains (low/mid/high), each 0..=1.
    /// Feed an EQ/filter bank with these; the built-in mixer folds
    /// the high band into its low-pass coefficient.
    pub air_bands: [f32; 3],
    /// Occlusion muffling factor 0..=1 (1 = no muffling). The
    /// mixer maps this to a one-pole low-pass coefficient.
    pub muffle: f32,
    /// Interaural delay to apply to the *far* ear, seconds (>= 0),
    /// and which ear is far: `delay_left` true means delay left.
    pub itd_seconds: f32,
    pub delay_left: bool,
    /// Playback-rate multiplier from relative radial velocity
    /// (1.0 = no shift). Clamped to a sane musical range.
    pub doppler: f32,
}

/// Air-absorption coefficients per metre for low/mid/high bands.
/// Chosen so high frequencies are clearly dulled by ~50 m while
/// lows carry; this is a perceptual model, not ISO 9613-1.
const AIR_COEFF: [f32; 3] = [0.0015, 0.006, 0.02];

/// Spatialize one source. Pure function, no allocation.
pub fn spatialize(source: &Source, listener: &Listener) -> SpatialGain {
    let (right, up, fwd) = listener.basis();
    let to_source = source.position - listener.position;
    let distance = to_source.length();
    let dir_world = if distance > 1e-6 {
        to_source * (1.0 / distance)
    } else {
        fwd
    };
    // Listener space: x right, y up, z behind.
    let dir = Vec3::new(
        dir_world.dot(right),
        dir_world.dot(up),
        -dir_world.dot(fwd),
    )
    .normalized();

    let azimuth = dir.x.atan2(-dir.z);
    let elevation = clamp(dir.y, -1.0, 1.0).asin();

    // --- distance attenuation (inverse, clamped) ---
    let min_d = source.min_distance.max(0.01);
    let mut distance_gain = (min_d / distance.max(min_d)).powf(source.rolloff.max(0.0));
    if source.max_distance > min_d {
        let fade_start = source.max_distance * 0.8;
        if distance >= source.max_distance {
            distance_gain = 0.0;
        } else if distance > fade_start {
            let t = (distance - fade_start) / (source.max_distance - fade_start);
            distance_gain *= 1.0 - t * t * (3.0 - 2.0 * t); // smoothstep out
        }
    }

    // --- directivity (dipole blend) ---
    let mut directivity_gain = 1.0;
    if source.directivity > 0.0 {
        let cosang = clamp(
            source.forward.normalized().dot(dir_world * -1.0),
            -1.0,
            1.0,
        );
        // Cardioid: 0.5*(1+cos) facing listener = 1, behind = 0.
        let cardioid = 0.5 * (1.0 + cosang);
        directivity_gain = 1.0 - clamp(source.directivity, 0.0, 1.0) * (1.0 - cardioid);
    }

    // --- occlusion ---
    let occ = clamp(source.occlusion, 0.0, 1.0);
    let occlusion_gain = 1.0 - 0.85 * occ;
    let muffle = 1.0 - 0.9 * occ;

    // --- air absorption bands ---
    let air = source.air_absorption.max(0.0);
    let mut air_bands = [1.0f32; 3];
    for (band, coeff) in air_bands.iter_mut().zip(AIR_COEFF.iter()) {
        *band = (-coeff * air * distance).exp();
    }

    // --- panning: equal-power on azimuth, head shadow, rear dip ---
    // Pan position -1 (left) .. +1 (right). Using sin(azimuth)
    // keeps sources behind from hard-panning to one ear.
    let pan = clamp(dir.x, -1.0, 1.0);
    let angle = (pan * 0.5 + 0.5) * std::f32::consts::FRAC_PI_2;
    let (mut gain_l, mut gain_r) = (angle.cos(), angle.sin());
    // Head shadow: far ear loses level, more at high frequency —
    // folded here as a broadband factor; `muffle`-style filtering
    // per ear is approximated by the mixer's shared low-pass.
    let shadow = 0.35 * pan.abs();
    if pan > 0.0 {
        gain_l *= 1.0 - shadow;
    } else {
        gain_r *= 1.0 - shadow;
    }
    // Behind the listener: slight level dip (no pinna model).
    let rear = clamp(dir.z, 0.0, 1.0);
    let rear_gain = 1.0 - 0.25 * rear;
    // Directly above/below collapses toward centre naturally via
    // dir.x → 0; add a small elevation dip for overhead sources.
    let elev_gain = 1.0 - 0.15 * clamp(dir.y, 0.0, 1.0);

    let common = source.gain.max(0.0)
        * distance_gain
        * directivity_gain
        * occlusion_gain
        * rear_gain
        * elev_gain;
    gain_l *= common;
    gain_r *= common;

    // --- ITD (Woodworth spherical-head approximation) ---
    let itd = (HEAD_RADIUS / SPEED_OF_SOUND) * (azimuth.sin().abs() + azimuth.abs().min(std::f32::consts::FRAC_PI_2));
    // Cap at the physical maximum for a human head (~0.7 ms).
    let itd_seconds = itd.min(0.000_7);

    // --- doppler ---
    // Radial velocity of source relative to listener, positive =
    // approaching. Guard against supersonic nonsense.
    let rel_vel = source.velocity - listener.velocity;
    let approaching = -rel_vel.dot(dir_world);
    let doppler = clamp(
        (SPEED_OF_SOUND + approaching) / SPEED_OF_SOUND,
        0.5,
        2.0,
    );

    SpatialGain {
        left: gain_l,
        right: gain_r,
        distance_gain,
        distance,
        azimuth,
        elevation,
        direction: dir,
        air_bands,
        muffle,
        itd_seconds,
        delay_left: pan > 0.0,
        doppler,
    }
}
