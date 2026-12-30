//! Clustered light assignment (Forward+ style light culling).
//!
//! Study takeaway (Unity Forward+ / clustered deferred in modern
//! pipelines, public docs; own implementation): many-light scenes
//! — a zoo at dusk with path lamps, habitat floods and shop
//! signs — stay cheap when lights are culled per screen cluster
//! instead of per object or per fragment over the whole light
//! list. The frustum is divided into a tile grid with exponential
//! depth slices (fine near the camera, coarse far away, matching
//! perspective), and each point/spot light is assigned to the
//! clusters its sphere overlaps.
//!
//! CPU reference implementation: assignment results feed a GPU
//! buffer in the renderer wiring; the algorithm and its caps are
//! verified here.

/// A light reduced to what culling needs: a bounding sphere.
/// Spot cones use their bounding sphere (conservative, simple).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CullLight {
    pub position: [f32; 3],
    pub radius_m: f32,
    pub casts_shadow: bool,
}

/// Cluster grid over a view frustum. Depth slices are exponential
/// between `near_m` and `far_m`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClusterGrid {
    pub tiles_x: u32,
    pub tiles_y: u32,
    pub depth_slices: u32,
    pub near_m: f32,
    pub far_m: f32,
    /// Half-angle tangents of the frustum (tan(fov_x/2),
    /// tan(fov_y/2)); cluster AABBs derive from these.
    pub tan_half_fov: [f32; 2],
}

impl Default for ClusterGrid {
    fn default() -> Self {
        // 16x9 tiles x 24 slices at 1080p ≈ 120px tiles.
        ClusterGrid {
            tiles_x: 16,
            tiles_y: 9,
            depth_slices: 24,
            near_m: 0.5,
            far_m: 200.0,
            tan_half_fov: [1.19, 0.67],
        }
    }
}

impl ClusterGrid {
    pub fn sanitised(&self) -> ClusterGrid {
        let near = if self.near_m.is_finite() && self.near_m > 0.01 {
            self.near_m
        } else {
            0.5
        };
        ClusterGrid {
            tiles_x: self.tiles_x.clamp(1, 64),
            tiles_y: self.tiles_y.clamp(1, 64),
            depth_slices: self.depth_slices.clamp(1, 64),
            near_m: near,
            far_m: if self.far_m.is_finite() && self.far_m > near + 0.1 {
                self.far_m
            } else {
                near + 100.0
            },
            tan_half_fov: [
                if self.tan_half_fov[0].is_finite() && self.tan_half_fov[0] > 0.01 {
                    self.tan_half_fov[0]
                } else {
                    1.0
                },
                if self.tan_half_fov[1].is_finite() && self.tan_half_fov[1] > 0.01 {
                    self.tan_half_fov[1]
                } else {
                    0.6
                },
            ],
        }
    }

    pub fn cluster_count(&self) -> usize {
        let g = self.sanitised();
        (g.tiles_x * g.tiles_y * g.depth_slices) as usize
    }

    /// Depth range `[near, far]` of slice `z` (exponential).
    pub fn slice_depth_range(&self, z: u32) -> (f32, f32) {
        let g = self.sanitised();
        let z = z.min(g.depth_slices - 1);
        let ratio = g.far_m / g.near_m;
        let a = g.near_m * ratio.powf(z as f32 / g.depth_slices as f32);
        let b = g.near_m * ratio.powf((z + 1) as f32 / g.depth_slices as f32);
        (a, b)
    }

    /// Slice index for a view depth, clamped into range.
    pub fn slice_for_depth(&self, depth_m: f32) -> u32 {
        let g = self.sanitised();
        if !depth_m.is_finite() || depth_m <= g.near_m {
            return 0;
        }
        let t = (depth_m / g.near_m).ln() / (g.far_m / g.near_m).ln();
        ((t * g.depth_slices as f32) as i64).clamp(0, g.depth_slices as i64 - 1) as u32
    }

    /// View-space AABB of cluster `(x, y, z)`. Camera looks down
    /// -Z; depths are positive distances in front.
    pub fn cluster_aabb(&self, x: u32, y: u32, z: u32) -> ([f32; 3], [f32; 3]) {
        let g = self.sanitised();
        let (d0, d1) = g.slice_depth_range(z);
        // NDC-like tile bounds in [-1, 1].
        let nx0 = (x as f32 / g.tiles_x as f32) * 2.0 - 1.0;
        let nx1 = ((x + 1) as f32 / g.tiles_x as f32) * 2.0 - 1.0;
        let ny0 = (y as f32 / g.tiles_y as f32) * 2.0 - 1.0;
        let ny1 = ((y + 1) as f32 / g.tiles_y as f32) * 2.0 - 1.0;
        let min = [
            (nx0 * g.tan_half_fov[0] * d0).min(nx0 * g.tan_half_fov[0] * d1),
            (ny0 * g.tan_half_fov[1] * d0).min(ny0 * g.tan_half_fov[1] * d1),
            -d1,
        ];
        let max = [
            (nx1 * g.tan_half_fov[0] * d0).max(nx1 * g.tan_half_fov[0] * d1),
            (ny1 * g.tan_half_fov[1] * d0).max(ny1 * g.tan_half_fov[1] * d1),
            -d0,
        ];
        (min, max)
    }

    fn index(&self, x: u32, y: u32, z: u32) -> usize {
        let g = self.sanitised();
        ((z * g.tiles_y + y) * g.tiles_x + x) as usize
    }
}

fn sphere_intersects_aabb(centre: [f32; 3], radius: f32, min: [f32; 3], max: [f32; 3]) -> bool {
    let mut dist2 = 0.0f32;
    for axis in 0..3 {
        let clamped = centre[axis].clamp(min[axis], max[axis]);
        let d = centre[axis] - clamped;
        dist2 += d * d;
    }
    dist2 <= radius * radius
}

/// Result of assigning lights to clusters.
#[derive(Debug, Clone, PartialEq)]
pub struct ClusterAssignment {
    /// Light indices per cluster, row-major (z, y, x).
    pub clusters: Vec<Vec<u32>>,
    /// Assignments dropped because a cluster hit its cap. Shadow
    /// casters are kept preferentially, so overflow drops the
    /// least important lights first.
    pub overflow_dropped: usize,
    /// Lights entirely outside the frustum depth range.
    pub culled_lights: usize,
}

/// Assign view-space lights to clusters. `max_per_cluster` caps
/// shader loop cost; when a cluster is full, a shadow-casting
/// light evicts a non-shadow light, otherwise the newcomer is
/// dropped and counted.
pub fn assign_lights(
    grid: &ClusterGrid,
    lights: &[CullLight],
    max_per_cluster: usize,
) -> ClusterAssignment {
    let g = grid.sanitised();
    let cap = max_per_cluster.max(1);
    let mut clusters: Vec<Vec<u32>> = vec![Vec::new(); g.cluster_count()];
    let mut overflow_dropped = 0usize;
    let mut culled_lights = 0usize;

    for (i, light) in lights.iter().enumerate() {
        let radius = if light.radius_m.is_finite() && light.radius_m > 0.0 {
            light.radius_m
        } else {
            continue;
        };
        if !light.position.iter().all(|v| v.is_finite()) {
            continue;
        }
        // View depth of the sphere's nearest/farthest extent.
        let centre_depth = -light.position[2];
        let depth_lo = centre_depth - radius;
        let depth_hi = centre_depth + radius;
        if depth_hi < g.near_m || depth_lo > g.far_m {
            culled_lights += 1;
            continue;
        }
        let z0 = g.slice_for_depth(depth_lo.max(g.near_m));
        let z1 = g.slice_for_depth(depth_hi.min(g.far_m));
        let mut placed_any = false;
        for z in z0..=z1 {
            for y in 0..g.tiles_y {
                for x in 0..g.tiles_x {
                    let (min, max) = g.cluster_aabb(x, y, z);
                    if !sphere_intersects_aabb(light.position, radius, min, max) {
                        continue;
                    }
                    placed_any = true;
                    let cell = &mut clusters[g.index(x, y, z)];
                    if cell.len() < cap {
                        cell.push(i as u32);
                    } else if light.casts_shadow {
                        // Evict a non-shadow light if one is present.
                        if let Some(pos) = cell
                            .iter()
                            .position(|&idx| !lights[idx as usize].casts_shadow)
                        {
                            cell[pos] = i as u32;
                            overflow_dropped += 1;
                        } else {
                            overflow_dropped += 1;
                        }
                    } else {
                        overflow_dropped += 1;
                    }
                }
            }
        }
        if !placed_any {
            culled_lights += 1;
        }
    }
    ClusterAssignment {
        clusters,
        overflow_dropped,
        culled_lights,
    }
}
