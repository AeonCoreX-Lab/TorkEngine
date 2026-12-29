//! Cluster-LOD hierarchy: screen-space-error cut selection over
//! a cluster DAG, with hysteresis, plus a deterministic hierarchy
//! planner over built meshlets.
//!
//! `tork_meshlet` already builds meshlet clusters and culls them
//! conservatively. The missing piece for far terrain/props is a
//! *hierarchy*: clusters grouped into coarser parent clusters
//! (recursively), so a distant object draws a handful of coarse
//! clusters — or, further still, an impostor
//! (`tork_crowdvat::far_impostor`, same screen-error formula) —
//! instead of every leaf meshlet.
//!
//! Model (the standard cluster-LOD / Nanite-style cut, own
//! implementation):
//!
//! - Each [`ClusterLodNode`] is one cluster at one level: bounds
//!   sphere, triangle count, and `geometric_error_m` — the
//!   worst-case deviation of this cluster's simplified geometry
//!   from the original, in metres, as measured by the cook that
//!   simplified it. Leaves (original meshlets) have error 0.
//! - A parent's error is >= every child's (coarser = more error);
//!   validation enforces it, because cut selection relies on it
//!   for the error guarantee.
//! - **Cut selection** ([`select_cluster_cut`]): walk from the
//!   roots; draw a node when its projected screen-space error
//!   fits the pixel budget, otherwise descend to its children.
//!   The selected set is a *cut*: every root-to-leaf path crosses
//!   exactly one selected node, and every selected node's
//!   projected error is within budget (leaves trivially). That
//!   guarantee is test-asserted.
//! - **Hysteresis** ([`ClusterLodSelector`]): per-node expanded/
//!   collapsed state with a ratio dead band around the budget, so
//!   a cluster hovering at the threshold does not pop between
//!   levels every frame. Same idea as the far-impostor switcher,
//!   one level down.
//! - **Planner** ([`plan_cluster_hierarchy`]): deterministic
//!   grouping of built meshlets into parent levels (spatial sort
//!   + fixed-size groups, enclosing-sphere bounds, summed
//!     triangle counts). The planner does **not** simplify geometry
//!     and does not invent a measured error: parent error is a
//!     documented conservative bound (see its docs) that a real
//!     simplification cook replaces with measured values. Planning
//!     numbers are labelled as such, never as proof.
//!
//! Honest limits: CPU reference only. No GPU dispatch, no
//! streaming of cluster pages, no software rasteriser, and no
//! simplified-geometry generation (meshoptimizer simplification
//! exists in `tork_modules`; wiring it as the cook that fills
//! parent geometry + measured error is queued). Nothing here is
//! claimed Nanite-equivalent.

use crate::cluster::MeshletSet;
use crate::cull::Frustum;

/// One cluster in the LOD hierarchy. Node identity is its index
/// in the node slice; `parent` must be a higher index than the
/// node itself (parents are appended after children), which makes
/// cycles unrepresentable in a validated hierarchy.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClusterLodNode {
    pub parent: Option<u32>,
    pub center: [f32; 3],
    pub radius: f32,
    /// Worst-case geometric deviation from the original mesh,
    /// metres. Leaves: 0. Parents: >= each child.
    pub geometric_error_m: f32,
    pub triangle_count: u32,
    /// Level: 0 = leaf meshlets, higher = coarser.
    pub level: u32,
}

impl ClusterLodNode {
    pub fn is_leaf(&self) -> bool {
        self.level == 0
    }
}

/// Why a hierarchy is not usable for cut selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClusterLodError {
    Empty,
    NonFiniteBounds {
        node: usize,
    },
    BadRadius {
        node: usize,
    },
    BadError {
        node: usize,
    },
    ParentOutOfRange {
        node: usize,
    },
    /// Parent index <= child index (would allow cycles).
    ParentNotAfterChild {
        node: usize,
    },
    /// Parent error below a child's: breaks the cut guarantee.
    ErrorNotMonotone {
        node: usize,
    },
    /// Parent level must exceed child level.
    LevelNotIncreasing {
        node: usize,
    },
    /// A leaf with non-zero error is not the original geometry.
    LeafErrorNonZero {
        node: usize,
    },
    NoRoots,
}

/// Validate a hierarchy. Selection functions assume this passed;
/// they stay total (no panic) on unvalidated input but the error
/// guarantee only holds for validated hierarchies.
pub fn validate_hierarchy(nodes: &[ClusterLodNode]) -> Result<(), ClusterLodError> {
    if nodes.is_empty() {
        return Err(ClusterLodError::Empty);
    }
    let mut roots = 0usize;
    for (i, n) in nodes.iter().enumerate() {
        if !n.center.iter().all(|v| v.is_finite()) {
            return Err(ClusterLodError::NonFiniteBounds { node: i });
        }
        if !n.radius.is_finite() || n.radius < 0.0 {
            return Err(ClusterLodError::BadRadius { node: i });
        }
        if !n.geometric_error_m.is_finite() || n.geometric_error_m < 0.0 {
            return Err(ClusterLodError::BadError { node: i });
        }
        if n.is_leaf() && n.geometric_error_m != 0.0 {
            return Err(ClusterLodError::LeafErrorNonZero { node: i });
        }
        if n.parent.is_none() {
            roots += 1;
        }
    }
    // Second pass: parent relations, after every node's own
    // fields are known sane (so a bad parent error reports as
    // BadError, not as a child's monotonicity failure).
    for (i, n) in nodes.iter().enumerate() {
        match n.parent {
            None => {}
            Some(p) => {
                let p = p as usize;
                if p >= nodes.len() {
                    return Err(ClusterLodError::ParentOutOfRange { node: i });
                }
                if p <= i {
                    return Err(ClusterLodError::ParentNotAfterChild { node: i });
                }
                if nodes[p].geometric_error_m < n.geometric_error_m {
                    return Err(ClusterLodError::ErrorNotMonotone { node: i });
                }
                if nodes[p].level <= n.level {
                    return Err(ClusterLodError::LevelNotIncreasing { node: i });
                }
            }
        }
    }
    if roots == 0 {
        return Err(ClusterLodError::NoRoots);
    }
    Ok(())
}

/// Camera/viewport inputs for projection. Identical formula to
/// `tork_crowdvat::far_impostor::ViewProjection` (duplicated so
/// neither crate depends on the other; tests in both pin the
/// same values).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClusterView {
    pub viewport_height_px: u32,
    pub fov_y_rad: f32,
}

impl Default for ClusterView {
    fn default() -> Self {
        Self {
            viewport_height_px: 1080,
            fov_y_rad: std::f32::consts::FRAC_PI_3,
        }
    }
}

impl ClusterView {
    pub fn focal_px(&self) -> f32 {
        let fov = if self.fov_y_rad.is_finite() {
            self.fov_y_rad.clamp(0.05, std::f32::consts::PI - 0.05)
        } else {
            std::f32::consts::FRAC_PI_3
        };
        self.viewport_height_px.max(1) as f32 / (2.0 * (fov * 0.5).tan())
    }

    /// Projected screen-space error (px) of `error_m` at
    /// `distance_m` (distance to the cluster centre minus its
    /// radius is the caller's conservative choice; see
    /// [`node_screen_error_px`]).
    pub fn screen_error_px(&self, error_m: f32, distance_m: f32) -> f32 {
        if !error_m.is_finite() || error_m <= 0.0 {
            return 0.0;
        }
        let d = if distance_m.is_finite() {
            distance_m.max(0.1)
        } else {
            0.1
        };
        error_m * self.focal_px() / d
    }
}

/// Conservative projected error of one node: distance measured to
/// the near side of its bounds sphere, so error is never
/// underestimated for a cluster the camera is close to.
pub fn node_screen_error_px(node: &ClusterLodNode, camera: [f32; 3], view: &ClusterView) -> f32 {
    let dx = node.center[0] - camera[0];
    let dy = node.center[1] - camera[1];
    let dz = node.center[2] - camera[2];
    let dist = (dx * dx + dy * dy + dz * dz).sqrt();
    view.screen_error_px(node.geometric_error_m, (dist - node.radius).max(0.1))
}

/// Result of a cut selection.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClusterCut {
    /// Selected node indices, ascending.
    pub selected: Vec<u32>,
    /// Sum of selected triangle counts (what would be drawn).
    pub triangle_count: u64,
    /// Largest projected error among selected non-leaf nodes, px.
    /// For a validated hierarchy this is <= the budget.
    pub max_error_px: f32,
    /// Nodes pruned by the frustum test (whole subtrees).
    pub frustum_pruned: usize,
}

fn children_map(nodes: &[ClusterLodNode]) -> Vec<Vec<u32>> {
    let mut children = vec![Vec::new(); nodes.len()];
    for (i, n) in nodes.iter().enumerate() {
        if let Some(p) = n.parent {
            if (p as usize) < nodes.len() {
                children[p as usize].push(i as u32);
            }
        }
    }
    children
}

/// Select the LOD cut for a camera: the coarsest clusters whose
/// projected error fits `max_error_px`.
///
/// `frustum`, when given, prunes whole subtrees whose bounds
/// sphere is outside (conservative, same test as
/// [`crate::cull`]); pruned subtrees contribute nothing and are
/// counted. Without a frustum every root path contributes exactly
/// one selected node.
pub fn select_cluster_cut(
    nodes: &[ClusterLodNode],
    camera: [f32; 3],
    view: &ClusterView,
    max_error_px: f32,
    frustum: Option<&Frustum>,
) -> ClusterCut {
    let budget = if max_error_px.is_finite() {
        max_error_px.max(0.0)
    } else {
        1.0
    };
    let children = children_map(nodes);
    let mut cut = ClusterCut::default();
    let mut stack: Vec<u32> = nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.parent.is_none())
        .map(|(i, _)| i as u32)
        .collect();
    while let Some(idx) = stack.pop() {
        let node = &nodes[idx as usize];
        if let Some(f) = frustum {
            if !f.sphere_visible(node.center, node.radius) {
                cut.frustum_pruned += 1;
                continue;
            }
        }
        let err = node_screen_error_px(node, camera, view);
        let kids = &children[idx as usize];
        if kids.is_empty() || err <= budget {
            cut.selected.push(idx);
            cut.triangle_count += node.triangle_count as u64;
            if !node.is_leaf() {
                cut.max_error_px = cut.max_error_px.max(err);
            }
        } else {
            stack.extend(kids.iter().copied());
        }
    }
    cut.selected.sort_unstable();
    cut
}

/// Stateful cut selector with per-node hysteresis.
///
/// Each internal node remembers whether it is currently expanded
/// (children drawn) or collapsed (itself drawn). It expands only
/// when its projected error exceeds `budget * (1 + ratio)` and
/// collapses only under `budget * (1 - ratio)`; inside the band
/// the previous state sticks, so a camera hovering at the
/// threshold distance does not pop clusters between levels.
/// The error guarantee relaxes by exactly the band: selected
/// error <= `budget * (1 + ratio)`.
#[derive(Debug, Clone)]
pub struct ClusterLodSelector {
    expanded: Vec<bool>,
    hysteresis_ratio: f32,
}

impl ClusterLodSelector {
    pub fn new(node_count: usize, hysteresis_ratio: f32) -> Self {
        Self {
            expanded: vec![false; node_count],
            hysteresis_ratio: if hysteresis_ratio.is_finite() {
                hysteresis_ratio.clamp(0.0, 0.9)
            } else {
                0.2
            },
        }
    }

    pub fn reset(&mut self) {
        self.expanded.iter_mut().for_each(|e| *e = false);
    }

    pub fn update(
        &mut self,
        nodes: &[ClusterLodNode],
        camera: [f32; 3],
        view: &ClusterView,
        max_error_px: f32,
        frustum: Option<&Frustum>,
    ) -> ClusterCut {
        if self.expanded.len() != nodes.len() {
            self.expanded = vec![false; nodes.len()];
        }
        let budget = if max_error_px.is_finite() {
            max_error_px.max(0.0)
        } else {
            1.0
        };
        let r = self.hysteresis_ratio;
        let children = children_map(nodes);
        let mut cut = ClusterCut::default();
        let mut stack: Vec<u32> = nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.parent.is_none())
            .map(|(i, _)| i as u32)
            .collect();
        while let Some(idx) = stack.pop() {
            let node = &nodes[idx as usize];
            if let Some(f) = frustum {
                if !f.sphere_visible(node.center, node.radius) {
                    cut.frustum_pruned += 1;
                    continue;
                }
            }
            let err = node_screen_error_px(node, camera, view);
            let kids = &children[idx as usize];
            if kids.is_empty() {
                cut.selected.push(idx);
                cut.triangle_count += node.triangle_count as u64;
                continue;
            }
            // Hysteresis state transition for this node.
            let expanded = if err > budget * (1.0 + r) {
                true
            } else if err < budget * (1.0 - r) {
                false
            } else {
                self.expanded[idx as usize]
            };
            self.expanded[idx as usize] = expanded;
            if expanded {
                stack.extend(kids.iter().copied());
            } else {
                cut.selected.push(idx);
                cut.triangle_count += node.triangle_count as u64;
                if !node.is_leaf() {
                    cut.max_error_px = cut.max_error_px.max(err);
                }
            }
        }
        cut.selected.sort_unstable();
        cut
    }
}

/// Plan a cluster hierarchy over built meshlets.
///
/// Leaves are the meshlets (level 0, error 0, bounds from
/// meshoptimizer). Each level groups the previous level's nodes
/// into spatially coherent groups of `group_size` (deterministic
/// sort by quantised centre, then chunk), creating one parent per
/// group: centre = centroid, radius = enclosing sphere over child
/// spheres, triangles = sum. Levels repeat until one root remains
/// or `max_levels` is reached (a forest is a valid hierarchy).
///
/// **Error bound, honestly:** no geometry is simplified here, so
/// there is no measured error. Parent error is set to
/// `max(child error, 0.25 * parent radius)` — a conservative
/// planning bound (a simplified cluster is assumed to deviate by
/// up to a quarter of its bounds radius) that keeps the hierarchy
/// monotone and usable for budgeting/cut experiments. A real cook
/// replaces it with the simplification's measured error; until
/// then, cuts from a planned hierarchy are estimates, and the
/// docs/tests say so.
pub fn plan_cluster_hierarchy(
    set: &MeshletSet,
    group_size: usize,
    max_levels: u32,
) -> Vec<ClusterLodNode> {
    let group_size = group_size.max(2);
    let mut nodes: Vec<ClusterLodNode> = set
        .meshlets
        .iter()
        .map(|m| ClusterLodNode {
            parent: None,
            center: m.bounds.center,
            radius: m.bounds.radius.max(0.0),
            geometric_error_m: 0.0,
            triangle_count: m.triangle_count,
            level: 0,
        })
        .collect();
    if nodes.is_empty() {
        return nodes;
    }
    let mut frontier: Vec<u32> = (0..nodes.len() as u32).collect();
    let mut level = 0u32;
    while frontier.len() > 1 && level < max_levels {
        level += 1;
        // Spatially coherent deterministic order: quantise centres
        // relative to the frontier extent, sort by (x, y, z) cell.
        let mut sorted = frontier.clone();
        sorted.sort_by(|&a, &b| {
            let (na, nb) = (&nodes[a as usize], &nodes[b as usize]);
            na.center[0]
                .partial_cmp(&nb.center[0])
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(
                    na.center[1]
                        .partial_cmp(&nb.center[1])
                        .unwrap_or(std::cmp::Ordering::Equal),
                )
                .then(
                    na.center[2]
                        .partial_cmp(&nb.center[2])
                        .unwrap_or(std::cmp::Ordering::Equal),
                )
                .then(a.cmp(&b))
        });
        let mut next_frontier = Vec::new();
        for group in sorted.chunks(group_size) {
            if group.len() == 1 {
                // Lone node carries up unchanged (still a root of
                // its subtree); no parent invented for it.
                next_frontier.push(group[0]);
                continue;
            }
            let mut center = [0.0f32; 3];
            for &c in group {
                for axis in 0..3 {
                    center[axis] += nodes[c as usize].center[axis];
                }
            }
            for c in center.iter_mut() {
                *c /= group.len() as f32;
            }
            let mut radius = 0.0f32;
            let mut triangles = 0u32;
            let mut child_error = 0.0f32;
            for &c in group {
                let n = &nodes[c as usize];
                let dx = n.center[0] - center[0];
                let dy = n.center[1] - center[1];
                let dz = n.center[2] - center[2];
                radius = radius.max((dx * dx + dy * dy + dz * dz).sqrt() + n.radius);
                triangles = triangles.saturating_add(n.triangle_count);
                child_error = child_error.max(n.geometric_error_m);
            }
            let parent_idx = nodes.len() as u32;
            for &c in group {
                nodes[c as usize].parent = Some(parent_idx);
            }
            nodes.push(ClusterLodNode {
                parent: None,
                center,
                radius,
                geometric_error_m: child_error.max(0.25 * radius),
                triangle_count: triangles,
                level,
            });
            next_frontier.push(parent_idx);
        }
        if next_frontier.len() == frontier.len() {
            break; // no progress (all lone nodes)
        }
        frontier = next_frontier;
    }
    nodes
}
