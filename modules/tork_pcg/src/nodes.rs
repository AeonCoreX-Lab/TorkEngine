//! Typed node definitions and their evaluation.
//!
//! Input arity / types per kind:
//! - `NoiseField`: 0 inputs -> Field
//! - `MaskThreshold`: 1 Field -> Field (mask set from heights)
//! - `Scatter`: 0 or 1 Field -> Points (masked-out cells rejected,
//!   points sit on the sampled height)
//! - `SplinePath`: 0 inputs -> Points along a Catmull-Rom spline
//! - `Filter`: 1 Points (+ optional Field to resample height/slope)
//!   -> Points
//! - `Jitter`: 1 Points -> Points
//! - `Merge`: 1+ Points -> Points (concatenated in input order)

use crate::graph::PcgError;
use crate::noise::fbm;
use crate::rng::Rng;
use crate::types::{Field, Point, Value};

#[derive(Clone, Debug, PartialEq)]
pub enum NodeKind {
    NoiseField {
        seed: u64,
        width: usize,
        depth: usize,
        cell: f32,
        origin: [f32; 2],
        /// World units per noise lattice unit (feature size).
        feature_size: f32,
        amplitude: f32,
        base_height: f32,
        octaves: u32,
    },
    MaskThreshold {
        threshold: f32,
        /// Keep cells with height >= threshold when true, <= otherwise.
        keep_above: bool,
    },
    Scatter {
        seed: u64,
        count: usize,
        /// XZ rectangle used when no field input is connected:
        /// (min, max). With a field, the field extent is used instead.
        area: ([f32; 2], [f32; 2]),
        /// Minimum spacing between accepted points (0 = off).
        /// Enforced by rejection; very dense requests may return
        /// fewer points than `count` after the attempt budget.
        min_distance: f32,
    },
    SplinePath {
        control_points: Vec<[f32; 3]>,
        /// Target arc-length spacing between emitted points.
        spacing: f32,
        /// Emit the final control point even if spacing doesn't land
        /// on it exactly.
        include_end: bool,
    },
    Filter {
        min_height: f32,
        max_height: f32,
        max_slope_deg: f32,
    },
    Jitter {
        seed: u64,
        /// Max XZ offset per axis (uniform in ±amount).
        position_amount: f32,
        /// Max yaw offset in radians (uniform in ±amount).
        yaw_amount: f32,
        /// Scale multiplier range (lo, hi).
        scale_range: (f32, f32),
    },
    Merge,
}

impl NodeKind {
    pub fn name(&self) -> &'static str {
        match self {
            NodeKind::NoiseField { .. } => "NoiseField",
            NodeKind::MaskThreshold { .. } => "MaskThreshold",
            NodeKind::Scatter { .. } => "Scatter",
            NodeKind::SplinePath { .. } => "SplinePath",
            NodeKind::Filter { .. } => "Filter",
            NodeKind::Jitter { .. } => "Jitter",
            NodeKind::Merge => "Merge",
        }
    }

    /// (min_inputs, max_inputs); `None` max = unbounded.
    pub fn arity(&self) -> (usize, Option<usize>) {
        match self {
            NodeKind::NoiseField { .. } | NodeKind::SplinePath { .. } => (0, Some(0)),
            NodeKind::MaskThreshold { .. } | NodeKind::Jitter { .. } => (1, Some(1)),
            NodeKind::Scatter { .. } | NodeKind::Filter { .. } => (1, Some(2)),
            NodeKind::Merge => (1, None),
        }
    }
}

fn expect_field<'a>(node: usize, inputs: &[&'a Value], slot: usize) -> Result<&'a Field, PcgError> {
    inputs[slot].as_field().ok_or(PcgError::TypeMismatch {
        node,
        expected: "Field",
        got: inputs[slot].kind_name(),
    })
}

fn expect_points<'a>(node: usize, inputs: &[&'a Value], slot: usize) -> Result<&'a [Point], PcgError> {
    inputs[slot].as_points().ok_or(PcgError::TypeMismatch {
        node,
        expected: "Points",
        got: inputs[slot].kind_name(),
    })
}

/// Evaluate one node. `inputs` are the already-evaluated values of its
/// upstream nodes, in connection order. Pure and deterministic: all
/// randomness comes from the node's own seed.
pub fn evaluate_node(node: usize, kind: &NodeKind, inputs: &[&Value]) -> Result<Value, PcgError> {
    // Scatter/Filter accept an optional second input; their minimum is
    // really "field optional" / "points required", handled below.
    let (min, max) = match kind {
        NodeKind::Scatter { .. } => (0, Some(1)),
        _ => kind.arity(),
    };
    if inputs.len() < min {
        return Err(PcgError::MissingInput { node, needed: min, got: inputs.len() });
    }
    if let Some(max) = max {
        if inputs.len() > max {
            return Err(PcgError::TooManyInputs { node, max, got: inputs.len() });
        }
    }

    match kind {
        NodeKind::NoiseField { seed, width, depth, cell, origin, feature_size, amplitude, base_height, octaves } => {
            if *width == 0 || *depth == 0 || *cell <= 0.0 || *feature_size <= 0.0 {
                return Err(PcgError::InvalidParameter { node, what: "width/depth/cell/feature_size must be > 0" });
            }
            let mut field = Field::new(*width, *depth, *cell, *origin);
            for z in 0..*depth {
                for x in 0..*width {
                    let wx = origin[0] + x as f32 * cell;
                    let wz = origin[1] + z as f32 * cell;
                    let n = fbm(wx / feature_size, wz / feature_size, *seed, *octaves);
                    field.heights[z * width + x] = base_height + amplitude * n;
                }
            }
            Ok(Value::Field(field))
        }

        NodeKind::MaskThreshold { threshold, keep_above } => {
            let mut field = expect_field(node, inputs, 0)?.clone();
            field.mask = Some(field.heights.iter().map(|&h| {
                if *keep_above { h >= *threshold } else { h <= *threshold }
            }).collect());
            Ok(Value::Field(field))
        }

        NodeKind::Scatter { seed, count, area, min_distance } => {
            let field = if inputs.is_empty() { None } else { Some(expect_field(node, inputs, 0)?) };
            let (lo, hi) = match field {
                Some(f) => f.extent(),
                None => *area,
            };
            if hi[0] < lo[0] || hi[1] < lo[1] {
                return Err(PcgError::InvalidParameter { node, what: "scatter area max < min" });
            }
            let mut rng = Rng::new(*seed);
            let mut points: Vec<Point> = Vec::with_capacity(*count);
            // Attempt budget bounds masked/dense rejection loops.
            let max_attempts = count.saturating_mul(200).max(1000);
            let mut attempts = 0usize;
            while points.len() < *count && attempts < max_attempts {
                attempts += 1;
                let x = rng.range(lo[0], hi[0]);
                let z = rng.range(lo[1], hi[1]);
                if let Some(f) = field {
                    if !f.sample_mask(x, z) { continue; }
                }
                if *min_distance > 0.0 {
                    let md2 = min_distance * min_distance;
                    let too_close = points.iter().any(|p: &Point| {
                        let dx = p.position[0] - x;
                        let dz = p.position[2] - z;
                        dx * dx + dz * dz < md2
                    });
                    if too_close { continue; }
                }
                let (y, slope) = match field {
                    Some(f) => (f.sample_height(x, z), f.sample_slope_deg(x, z)),
                    None => (0.0, 0.0),
                };
                let mut p = Point::new([x, y, z]);
                p.height = y;
                p.slope_deg = slope;
                points.push(p);
            }
            Ok(Value::Points(points))
        }

        NodeKind::SplinePath { control_points, spacing, include_end } => {
            if control_points.len() < 2 {
                return Err(PcgError::InvalidParameter { node, what: "spline needs >= 2 control points" });
            }
            if *spacing <= 0.0 {
                return Err(PcgError::InvalidParameter { node, what: "spacing must be > 0" });
            }
            Ok(Value::Points(spline_points(control_points, *spacing, *include_end)))
        }

        NodeKind::Filter { min_height, max_height, max_slope_deg } => {
            let points = expect_points(node, inputs, 0)?;
            let field = if inputs.len() > 1 { Some(expect_field(node, inputs, 1)?) } else { None };
            let kept = points.iter().copied().filter(|p| {
                let (h, slope) = match field {
                    Some(f) => (
                        f.sample_height(p.position[0], p.position[2]),
                        f.sample_slope_deg(p.position[0], p.position[2]),
                    ),
                    None => (p.height, p.slope_deg),
                };
                h >= *min_height && h <= *max_height && slope <= *max_slope_deg
            }).collect();
            Ok(Value::Points(kept))
        }

        NodeKind::Jitter { seed, position_amount, yaw_amount, scale_range } => {
            let points = expect_points(node, inputs, 0)?;
            let mut rng = Rng::new(*seed);
            let out = points.iter().map(|p| {
                let mut q = *p;
                q.position[0] += rng.range(-position_amount, *position_amount);
                q.position[2] += rng.range(-position_amount, *position_amount);
                q.yaw += rng.range(-yaw_amount, *yaw_amount);
                q.scale *= rng.range(scale_range.0, scale_range.1);
                q
            }).collect();
            Ok(Value::Points(out))
        }

        NodeKind::Merge => {
            let mut out = Vec::new();
            for slot in 0..inputs.len() {
                out.extend_from_slice(expect_points(node, inputs, slot)?);
            }
            Ok(Value::Points(out))
        }
    }
}

/// Catmull-Rom spline through `control`, resampled by approximate arc
/// length (dense polyline, then walk at `spacing` intervals). Yaw is
/// set from the local tangent (atan2 of XZ direction).
fn spline_points(control: &[[f32; 3]], spacing: f32, include_end: bool) -> Vec<Point> {
    // Dense samples per segment.
    const SUBDIV: usize = 64;
    let mut dense: Vec<[f32; 3]> = Vec::new();
    let get = |i: isize| -> [f32; 3] {
        control[i.clamp(0, control.len() as isize - 1) as usize]
    };
    for seg in 0..control.len() - 1 {
        let (p0, p1, p2, p3) = (get(seg as isize - 1), get(seg as isize), get(seg as isize + 1), get(seg as isize + 2));
        for s in 0..SUBDIV {
            let t = s as f32 / SUBDIV as f32;
            dense.push(catmull_rom(p0, p1, p2, p3, t));
        }
    }
    dense.push(*control.last().unwrap());

    // Arc-length walk.
    let mut points = Vec::new();
    let mut next_at = 0.0f32;
    let mut travelled = 0.0f32;
    for i in 0..dense.len() {
        if i > 0 {
            travelled += dist(dense[i - 1], dense[i]);
        }
        if travelled + 1e-6 >= next_at {
            let tangent = if i + 1 < dense.len() {
                sub3(dense[i + 1], dense[i])
            } else {
                sub3(dense[i], dense[i - 1])
            };
            let mut p = Point::new(dense[i]);
            p.yaw = tangent[0].atan2(tangent[2]);
            points.push(p);
            next_at = travelled + spacing;
        }
    }
    if include_end {
        let end = *control.last().unwrap();
        if points.last().map(|p| dist(p.position, end) > 1e-6).unwrap_or(true) {
            let tangent = sub3(end, dense[dense.len() - 2]);
            let mut p = Point::new(end);
            p.yaw = tangent[0].atan2(tangent[2]);
            points.push(p);
        }
    }
    points
}

fn catmull_rom(p0: [f32; 3], p1: [f32; 3], p2: [f32; 3], p3: [f32; 3], t: f32) -> [f32; 3] {
    let t2 = t * t;
    let t3 = t2 * t;
    let mut out = [0.0f32; 3];
    for i in 0..3 {
        out[i] = 0.5 * ((2.0 * p1[i])
            + (-p0[i] + p2[i]) * t
            + (2.0 * p0[i] - 5.0 * p1[i] + 4.0 * p2[i] - p3[i]) * t2
            + (-p0[i] + 3.0 * p1[i] - 3.0 * p2[i] + p3[i]) * t3);
    }
    out
}

fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = sub3(a, b);
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}
