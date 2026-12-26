//! Deadzone and response-curve shaping for analog inputs.
//!
//! Raw stick/trigger values in `[-1, 1]` (axes) or unit discs
//! (sticks) are shaped in three steps: inner deadzone (ignore
//! drift near centre), rescale the remaining travel to `[0, 1]`,
//! then a response curve (fine control near centre, full speed at
//! the edge). An outer deadzone (saturation point) lets worn
//! sticks still reach full deflection.
//!
//! Non-finite input shapes to 0 — a disconnected device reporting
//! NaN must not fling the camera.

/// Response curve applied to normalised magnitude in `[0, 1]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ResponseCurve {
    Linear,
    /// `x^2`: gentle near centre.
    Quadratic,
    /// `x^3`: very gentle near centre.
    Cubic,
    /// `x^exponent` with a caller exponent (clamped to `[0.1, 8]`;
    /// below 1 boosts small inputs, above 1 softens them).
    Power(f32),
}

impl ResponseCurve {
    /// Apply the curve to a magnitude in `[0, 1]` (clamped).
    pub fn apply(&self, x: f32) -> f32 {
        let x = if x.is_finite() { x.clamp(0.0, 1.0) } else { 0.0 };
        match *self {
            ResponseCurve::Linear => x,
            ResponseCurve::Quadratic => x * x,
            ResponseCurve::Cubic => x * x * x,
            ResponseCurve::Power(e) => {
                let e = if e.is_finite() { e.clamp(0.1, 8.0) } else { 1.0 };
                x.powf(e)
            }
        }
    }
}

/// Shaping parameters shared by axes and sticks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapingParams {
    /// Inner deadzone in `[0, 0.9]`: magnitudes at or below this
    /// read as 0.
    pub deadzone: f32,
    /// Outer deadzone (saturation) in `[deadzone, 1]`: magnitudes
    /// at or above this read as full deflection. 1.0 = only the
    /// physical edge is full.
    pub saturation: f32,
    pub curve: ResponseCurve,
}

impl Default for ShapingParams {
    fn default() -> Self {
        ShapingParams {
            deadzone: 0.12,
            saturation: 1.0,
            curve: ResponseCurve::Linear,
        }
    }
}

impl ShapingParams {
    /// Clamp parameters into a usable range (deadzone below
    /// saturation, both finite) instead of failing: shaping runs
    /// per-frame on user settings and must never produce NaN.
    pub fn sanitised(&self) -> ShapingParams {
        let deadzone = if self.deadzone.is_finite() {
            self.deadzone.clamp(0.0, 0.9)
        } else {
            0.0
        };
        let saturation = if self.saturation.is_finite() {
            self.saturation.clamp(deadzone + 0.01, 1.0)
        } else {
            1.0
        };
        ShapingParams {
            deadzone,
            saturation,
            curve: self.curve,
        }
    }

    /// Map a raw magnitude to shaped `[0, 1]`: deadzone cut,
    /// rescale, curve.
    pub fn shape_magnitude(&self, magnitude: f32) -> f32 {
        let p = self.sanitised();
        let m = if magnitude.is_finite() {
            magnitude.abs()
        } else {
            0.0
        };
        if m <= p.deadzone {
            return 0.0;
        }
        let normalised = ((m - p.deadzone) / (p.saturation - p.deadzone)).clamp(0.0, 1.0);
        p.curve.apply(normalised)
    }
}

/// Shape one axis value in `[-1, 1]`, preserving sign.
pub fn shape_axis(value: f32, params: &ShapingParams) -> f32 {
    if !value.is_finite() {
        return 0.0;
    }
    let shaped = params.shape_magnitude(value.abs());
    if value < 0.0 {
        -shaped
    } else {
        shaped
    }
}

/// Shape a stick vector with a **radial** deadzone: direction is
/// preserved exactly, only magnitude is shaped. (Axial deadzones
/// distort diagonals; radial is the correct default for movement
/// and camera sticks.)
pub fn shape_stick(x: f32, y: f32, params: &ShapingParams) -> (f32, f32) {
    if !x.is_finite() || !y.is_finite() {
        return (0.0, 0.0);
    }
    let magnitude = (x * x + y * y).sqrt();
    if magnitude <= 1e-8 {
        return (0.0, 0.0);
    }
    let shaped = params.shape_magnitude(magnitude);
    if shaped == 0.0 {
        return (0.0, 0.0);
    }
    let scale = shaped / magnitude;
    (x * scale, y * scale)
}
