//! Colour-vision deficiency simulation and correction.
//!
//! Simulation uses the Machado, Oliveira & Fernandes (2009)
//! matrices at severity 1.0 (full dichromacy), applied in **linear
//! RGB**. Correction is daltonization: the error between the
//! original and simulated colour is shifted into channels the
//! viewer can distinguish, so colours that collapse together under
//! simulation separate again.
//!
//! Colours are `[f32; 3]` linear RGB, nominally in `[0, 1]`;
//! outputs clamp to `[0, 1]`, non-finite channels read as 0. The
//! renderer wiring converts sRGB <-> linear at the edges; doing
//! the math in sRGB space would be wrong and is not offered.

/// Colour-vision deficiency type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ColorblindKind {
    /// Red-blind (L-cone absent).
    Protanopia,
    /// Green-blind (M-cone absent). The most common form.
    Deuteranopia,
    /// Blue-blind (S-cone absent). Rare.
    Tritanopia,
}

impl ColorblindKind {
    pub const ALL: [ColorblindKind; 3] = [
        ColorblindKind::Protanopia,
        ColorblindKind::Deuteranopia,
        ColorblindKind::Tritanopia,
    ];

    /// Machado et al. (2009) simulation matrix, severity 1.0,
    /// row-major: `out[i] = sum_j m[i][j] * in[j]`.
    pub fn simulation_matrix(&self) -> [[f32; 3]; 3] {
        match self {
            ColorblindKind::Protanopia => [
                [0.152286, 1.052583, -0.204868],
                [0.114503, 0.786281, 0.099216],
                [-0.003882, -0.048116, 1.051998],
            ],
            ColorblindKind::Deuteranopia => [
                [0.367322, 0.860646, -0.227968],
                [0.280085, 0.672501, 0.047413],
                [-0.011820, 0.042940, 0.968881],
            ],
            ColorblindKind::Tritanopia => [
                [1.255528, -0.076749, -0.178779],
                [-0.078411, 0.930809, 0.147602],
                [0.004733, 0.691367, 0.303967],
            ],
        }
    }

    /// Daltonization error-shift matrix: how the simulation error
    /// is redistributed into visible channels. Standard form used
    /// by daltonization filters (error in the missing channel is
    /// pushed into the other two).
    fn correction_matrix(&self) -> [[f32; 3]; 3] {
        match self {
            // Red error -> green and blue.
            ColorblindKind::Protanopia => [
                [0.0, 0.0, 0.0],
                [0.7, 1.0, 0.0],
                [0.7, 0.0, 1.0],
            ],
            // Green error -> red and blue.
            ColorblindKind::Deuteranopia => [
                [1.0, 0.7, 0.0],
                [0.0, 0.0, 0.0],
                [0.0, 0.7, 1.0],
            ],
            // Blue error -> red and green.
            ColorblindKind::Tritanopia => [
                [1.0, 0.0, 0.7],
                [0.0, 1.0, 0.7],
                [0.0, 0.0, 0.0],
            ],
        }
    }
}

fn clean(rgb: [f32; 3]) -> [f32; 3] {
    [
        if rgb[0].is_finite() { rgb[0] } else { 0.0 },
        if rgb[1].is_finite() { rgb[1] } else { 0.0 },
        if rgb[2].is_finite() { rgb[2] } else { 0.0 },
    ]
}

fn apply(m: &[[f32; 3]; 3], rgb: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * rgb[0] + m[0][1] * rgb[1] + m[0][2] * rgb[2],
        m[1][0] * rgb[0] + m[1][1] * rgb[1] + m[1][2] * rgb[2],
        m[2][0] * rgb[0] + m[2][1] * rgb[1] + m[2][2] * rgb[2],
    ]
}

fn clamp01(rgb: [f32; 3]) -> [f32; 3] {
    [
        rgb[0].clamp(0.0, 1.0),
        rgb[1].clamp(0.0, 1.0),
        rgb[2].clamp(0.0, 1.0),
    ]
}

/// Simulate how `rgb` (linear) appears under the deficiency.
pub fn simulate(rgb: [f32; 3], kind: ColorblindKind) -> [f32; 3] {
    clamp01(apply(&kind.simulation_matrix(), clean(rgb)))
}

/// Daltonize `rgb` (linear) for the deficiency: simulate, take the
/// error, shift it into distinguishable channels, add back.
/// `strength` in `[0, 1]` blends between the original (0) and full
/// correction (1); out-of-range/non-finite strength clamps.
pub fn correct(rgb: [f32; 3], kind: ColorblindKind, strength: f32) -> [f32; 3] {
    let rgb = clean(rgb);
    let strength = if strength.is_finite() {
        strength.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if strength == 0.0 {
        return clamp01(rgb);
    }
    let simulated = apply(&kind.simulation_matrix(), rgb);
    let error = [
        rgb[0] - simulated[0],
        rgb[1] - simulated[1],
        rgb[2] - simulated[2],
    ];
    let shifted = apply(&kind.correction_matrix(), error);
    clamp01([
        rgb[0] + shifted[0] * strength,
        rgb[1] + shifted[1] * strength,
        rgb[2] + shifted[2] * strength,
    ])
}

/// Simulate a whole image in place-ish (returns a new vec). For
/// editor preview: "show me the game as a deuteranope sees it".
pub fn simulate_image(image: &[[f32; 3]], kind: ColorblindKind) -> Vec<[f32; 3]> {
    image.iter().map(|&px| simulate(px, kind)).collect()
}

/// Correct a whole image (returns a new vec).
pub fn correct_image(image: &[[f32; 3]], kind: ColorblindKind, strength: f32) -> Vec<[f32; 3]> {
    image.iter().map(|&px| correct(px, kind, strength)).collect()
}
