//! Perimeter search-ring allocation around a last known position.

#[derive(Clone, Debug)]
pub struct PerimeterPlan {
    pub center: [f32; 2],
    /// Outer ring radius, metres.
    pub radius_m: f32,
    /// Assigned unit positions on the ring(s).
    pub unit_positions: Vec<[f32; 2]>,
}

/// Plan a search perimeter: the suspect could have travelled
/// `suspect_max_speed_mps * elapsed_s` from the last known
/// position, so the outer ring sits at that radius (floored at
/// `min_radius_m`). Units spread evenly by angle; with 8+ units,
/// a third form an inner ring at 55% radius to catch doubling
/// back. `angle_offset_rad` rotates the whole pattern (e.g. to
/// bias a gap toward a road).
pub fn plan_perimeter(
    center: [f32; 2],
    elapsed_s: f32,
    suspect_max_speed_mps: f32,
    unit_count: usize,
    min_radius_m: f32,
    angle_offset_rad: f32,
) -> PerimeterPlan {
    let radius = (suspect_max_speed_mps.max(0.0) * elapsed_s.max(0.0)).max(min_radius_m);
    let mut positions = Vec::with_capacity(unit_count);
    let (outer, inner) = if unit_count >= 8 {
        let inner = unit_count / 3;
        (unit_count - inner, inner)
    } else {
        (unit_count, 0)
    };
    let place = |positions: &mut Vec<[f32; 2]>, count: usize, r: f32, phase: f32| {
        for i in 0..count {
            let a = angle_offset_rad + phase
                + (i as f32 / count.max(1) as f32) * std::f32::consts::TAU;
            positions.push([center[0] + r * a.cos(), center[1] + r * a.sin()]);
        }
    };
    place(&mut positions, outer, radius, 0.0);
    if inner > 0 {
        // Inner ring staggered half a step against the outer ring.
        let phase = std::f32::consts::PI / inner.max(1) as f32;
        place(&mut positions, inner, radius * 0.55, phase);
    }
    PerimeterPlan {
        center,
        radius_m: radius,
        unit_positions: positions,
    }
}

impl PerimeterPlan {
    /// Area enclosed by the outer ring, km^2 — how hopeless the
    /// search has become.
    pub fn search_area_km2(&self) -> f32 {
        std::f32::consts::PI * self.radius_m * self.radius_m / 1.0e6
    }
}
