//! Procedural flora growth: L-systems + space colonization.
//!
//! Design sources (ideas only, own implementation):
//! - P. Prusinkiewicz & A. Lindenmayer, *The Algorithmic
//!   Beauty of Plants* (1990): bracketed L-systems rewritten
//!   in parallel, interpreted by a 3D turtle.
//! - A. Runions, B. Lane & P. Prusinkiewicz, "Modeling Trees
//!   with a Space Colonization Algorithm", Eurographics
//!   Workshop on Natural Phenomena 2007: attraction points in
//!   a crown envelope pull branch tips; points within the
//!   kill distance are consumed; branch radii follow the
//!   pipe model `r^n = sum(r_child^n)`, n in [2, 3].
//!
//! Both generators emit the same output contract —
//! [`Skeleton`] (nodes with parent, radius, depth), leaf
//! [`LeafInstance`]s, and a generalised-cylinder branch mesh
//! ([`build_branch_mesh`]) with parallel-transport frames —
//! so the renderer/instancing layer does not care which
//! generator grew a tree. Everything is deterministic for a
//! given seed: same seed, same tree, on every platform
//! (integer RNG, no hash-map iteration order).
//!
//! This is cook/editor-time generation. Runtime cost is the
//! mesh + instances it emits; nothing here runs per frame.
//! Budget phone builds ship pre-grown assets and can compile
//! this module out entirely.
//!
//! Honest limits: no species-accurate phyllotaxis, no
//! self-shadowing or light competition beyond attraction
//! point competition, leaves are instances for the renderer
//! to card/mesh, bark UVs are cylindrical (no branch-junction
//! blending), and space colonization uses a brute-force
//! nearest-node search (fine for thousands of points at cook
//! time; a spatial hash is the upgrade if profiles demand).

use std::collections::HashMap;

/// Deterministic RNG (xorshift64*). Platform-independent.
#[derive(Clone, Debug)]
pub struct GrowthRng {
    state: u64,
}

impl GrowthRng {
    pub fn new(seed: u64) -> Self {
        Self {
            state: if seed == 0 {
                0x9E37_79B9_7F4A_7C15
            } else {
                seed
            },
        }
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    /// Uniform in [0, 1).
    pub fn next_f32(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.next_f32()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkeletonNode {
    pub position: [f32; 3],
    /// Index of the parent node, `None` for the root.
    pub parent: Option<usize>,
    pub radius: f32,
    pub depth: u32,
}

/// One leaf/organ instance for the renderer's instancing
/// path (MultiMesh-style): position, facing direction,
/// uniform scale, and a per-instance seed for colour/phase
/// variation in the shader.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LeafInstance {
    pub position: [f32; 3],
    pub direction: [f32; 3],
    pub scale: f32,
    pub seed: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Skeleton {
    pub nodes: Vec<SkeletonNode>,
    pub leaves: Vec<LeafInstance>,
}

impl Skeleton {
    /// Branch segments as (parent_index, node_index) pairs.
    pub fn segments(&self) -> Vec<(usize, usize)> {
        self.nodes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| n.parent.map(|p| (p, i)))
            .collect()
    }
    pub fn height(&self) -> f32 {
        self.nodes.iter().map(|n| n.position[1]).fold(0.0, f32::max)
    }
    pub fn bounds(&self) -> ([f32; 3], [f32; 3]) {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for n in &self.nodes {
            for a in 0..3 {
                lo[a] = lo[a].min(n.position[a]);
                hi[a] = hi[a].max(n.position[a]);
            }
        }
        if self.nodes.is_empty() {
            return ([0.0; 3], [0.0; 3]);
        }
        (lo, hi)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrowthError {
    NonFinite,
    BadParameter,
    TooLarge,
}

// ---------- small vec helpers ----------
fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn scale(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn len(a: [f32; 3]) -> f32 {
    dot(a, a).sqrt()
}
fn normalize(a: [f32; 3]) -> [f32; 3] {
    let l = len(a);
    if l < 1e-9 {
        [0.0, 1.0, 0.0]
    } else {
        scale(a, 1.0 / l)
    }
}
/// Rotate `v` around unit `axis` by `angle` (Rodrigues).
fn rotate(v: [f32; 3], axis: [f32; 3], angle: f32) -> [f32; 3] {
    let (s, c) = angle.sin_cos();
    add(
        add(scale(v, c), scale(cross(axis, v), s)),
        scale(axis, dot(axis, v) * (1.0 - c)),
    )
}

// ---------- L-system ----------

/// One production: symbol -> replacement, with a weight for
/// stochastic choice among productions of the same symbol.
#[derive(Clone, Debug)]
pub struct Production {
    pub symbol: char,
    pub replacement: String,
    pub weight: f32,
}

#[derive(Clone, Debug)]
pub struct LSystem {
    pub axiom: String,
    pub productions: Vec<Production>,
    pub iterations: u32,
    /// Hard cap on rewritten string length (runaway guard).
    pub max_symbols: usize,
}

impl LSystem {
    /// A classic ABOP-style branching tree grammar.
    pub fn tree(iterations: u32) -> Self {
        Self {
            axiom: "X".to_string(),
            productions: vec![
                Production {
                    symbol: 'X',
                    replacement: "F[+X][-X][&X]FX".to_string(),
                    weight: 3.0,
                },
                Production {
                    symbol: 'X',
                    replacement: "F[+X]F[-X]+X".to_string(),
                    weight: 1.0,
                },
                Production {
                    symbol: 'F',
                    replacement: "FF".to_string(),
                    weight: 1.0,
                },
            ],
            iterations,
            max_symbols: 200_000,
        }
    }

    /// Parallel rewriting. Deterministic for a given seed:
    /// stochastic choices draw from the seeded RNG in string
    /// order.
    pub fn rewrite(&self, seed: u64) -> Result<String, GrowthError> {
        if self.max_symbols == 0 || self.iterations > 32 {
            return Err(GrowthError::BadParameter);
        }
        let mut by_symbol: HashMap<char, Vec<&Production>> = HashMap::new();
        for p in &self.productions {
            if !p.weight.is_finite() || p.weight <= 0.0 {
                return Err(GrowthError::BadParameter);
            }
            by_symbol.entry(p.symbol).or_default().push(p);
        }
        let mut rng = GrowthRng::new(seed);
        let mut current = self.axiom.clone();
        for _ in 0..self.iterations {
            let mut next = String::with_capacity(current.len() * 2);
            for ch in current.chars() {
                match by_symbol.get(&ch) {
                    None => next.push(ch),
                    Some(options) if options.len() == 1 => next.push_str(&options[0].replacement),
                    Some(options) => {
                        let total: f32 = options.iter().map(|p| p.weight).sum();
                        let mut pick = rng.next_f32() * total;
                        let mut chosen = options[options.len() - 1];
                        for opt in options {
                            pick -= opt.weight;
                            if pick <= 0.0 {
                                chosen = opt;
                                break;
                            }
                        }
                        next.push_str(&chosen.replacement);
                    }
                }
                if next.len() > self.max_symbols {
                    return Err(GrowthError::TooLarge);
                }
            }
            current = next;
        }
        Ok(current)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct TurtleParams {
    pub step_length: f32,
    /// Branching angle in radians.
    pub angle_rad: f32,
    pub trunk_radius: f32,
    /// Radius multiplier per bracket depth, in (0, 1].
    pub radius_taper: f32,
    /// Length multiplier per bracket depth, in (0, 1].
    pub length_taper: f32,
    /// Random angle jitter amplitude (radians), seeded.
    pub jitter_rad: f32,
    /// Upward tropism strength in [0, 1]: heading is bent
    /// toward +Y by this fraction after each step.
    pub tropism: f32,
    pub leaf_scale: f32,
    /// Emit a leaf at every terminal `X` and at segment ends
    /// deeper than this depth. `u32::MAX` disables the latter.
    pub leaf_min_depth: u32,
}

impl Default for TurtleParams {
    fn default() -> Self {
        Self {
            step_length: 0.35,
            angle_rad: 0.42,
            trunk_radius: 0.09,
            radius_taper: 0.72,
            length_taper: 0.88,
            jitter_rad: 0.05,
            tropism: 0.08,
            leaf_scale: 0.35,
            leaf_min_depth: 3,
        }
    }
}

#[derive(Clone, Copy)]
struct TurtleState {
    position: [f32; 3],
    heading: [f32; 3],
    left: [f32; 3],
    up: [f32; 3],
    depth: u32,
    node: usize,
}

/// Interpret an L-system string with a 3D turtle.
/// Symbols: `F` step+segment, `f` step without segment,
/// `+`/`-` yaw, `&`/`^` pitch, `\`/`/` roll, `|` turn
/// around, `[`/`]` push/pop, `L` leaf instance, `X` terminal
/// (leaf if deep enough). Unknown symbols are ignored, as in
/// ABOP convention.
pub fn interpret_lsystem(
    program: &str,
    params: &TurtleParams,
    seed: u64,
) -> Result<Skeleton, GrowthError> {
    let scalars = [
        params.step_length,
        params.angle_rad,
        params.trunk_radius,
        params.radius_taper,
        params.length_taper,
        params.jitter_rad,
        params.tropism,
        params.leaf_scale,
    ];
    if scalars.iter().any(|v| !v.is_finite()) {
        return Err(GrowthError::NonFinite);
    }
    if params.step_length <= 0.0
        || params.trunk_radius <= 0.0
        || !(0.0 < params.radius_taper && params.radius_taper <= 1.0)
        || !(0.0 < params.length_taper && params.length_taper <= 1.0)
        || !(0.0..=1.0).contains(&params.tropism)
    {
        return Err(GrowthError::BadParameter);
    }
    let mut rng = GrowthRng::new(seed ^ 0xA076_1D64_78BD_642F);
    let mut skeleton = Skeleton::default();
    skeleton.nodes.push(SkeletonNode {
        position: [0.0, 0.0, 0.0],
        parent: None,
        radius: params.trunk_radius,
        depth: 0,
    });
    let mut state = TurtleState {
        position: [0.0, 0.0, 0.0],
        heading: [0.0, 1.0, 0.0],
        left: [1.0, 0.0, 0.0],
        up: [0.0, 0.0, 1.0],
        depth: 0,
        node: 0,
    };
    let mut stack: Vec<TurtleState> = Vec::new();
    let jitter = |rng: &mut GrowthRng| -> f32 {
        if params.jitter_rad > 0.0 {
            rng.range(-params.jitter_rad, params.jitter_rad)
        } else {
            0.0
        }
    };
    for ch in program.chars() {
        match ch {
            'F' | 'f' => {
                let length = params.step_length * params.length_taper.powi(state.depth as i32);
                state.position = add(state.position, scale(state.heading, length));
                if ch == 'F' {
                    let radius = params.trunk_radius * params.radius_taper.powi(state.depth as i32);
                    skeleton.nodes.push(SkeletonNode {
                        position: state.position,
                        parent: Some(state.node),
                        radius: radius.max(0.002),
                        depth: state.depth,
                    });
                    state.node = skeleton.nodes.len() - 1;
                    if state.depth >= params.leaf_min_depth {
                        skeleton.leaves.push(LeafInstance {
                            position: state.position,
                            direction: state.heading,
                            scale: params.leaf_scale,
                            seed: rng.next_u64() as u32,
                        });
                    }
                }
                if params.tropism > 0.0 {
                    state.heading = normalize(add(
                        scale(state.heading, 1.0 - params.tropism),
                        [0.0, params.tropism, 0.0],
                    ));
                    state.left = normalize(cross([0.0, 0.0, 1.0], state.heading));
                    if len(state.left) < 1e-6 {
                        state.left = [1.0, 0.0, 0.0];
                    }
                    state.up = cross(state.heading, state.left);
                }
            }
            '+' | '-' => {
                let a = params.angle_rad + jitter(&mut rng);
                let a = if ch == '+' { a } else { -a };
                state.heading = rotate(state.heading, state.up, a);
                state.left = rotate(state.left, state.up, a);
            }
            '&' | '^' => {
                let a = params.angle_rad + jitter(&mut rng);
                let a = if ch == '&' { a } else { -a };
                state.heading = rotate(state.heading, state.left, a);
                state.up = rotate(state.up, state.left, a);
            }
            '\\' | '/' => {
                let a = params.angle_rad + jitter(&mut rng);
                let a = if ch == '\\' { a } else { -a };
                state.left = rotate(state.left, state.heading, a);
                state.up = rotate(state.up, state.heading, a);
            }
            '|' => {
                state.heading = scale(state.heading, -1.0);
                state.left = scale(state.left, -1.0);
            }
            '[' => {
                stack.push(state);
                state.depth += 1;
            }
            ']' => {
                if let Some(prev) = stack.pop() {
                    state = prev;
                }
            }
            'L' => {
                skeleton.leaves.push(LeafInstance {
                    position: state.position,
                    direction: state.heading,
                    scale: params.leaf_scale,
                    seed: rng.next_u64() as u32,
                });
            }
            'X' => {
                if state.depth >= 1 {
                    skeleton.leaves.push(LeafInstance {
                        position: state.position,
                        direction: state.heading,
                        scale: params.leaf_scale,
                        seed: rng.next_u64() as u32,
                    });
                }
            }
            _ => {}
        }
        if skeleton.nodes.len() > 1_000_000 {
            return Err(GrowthError::TooLarge);
        }
    }
    Ok(skeleton)
}

// ---------- Space colonization ----------

#[derive(Clone, Copy, Debug)]
pub struct ColonizationParams {
    /// Crown envelope centre and radii (ellipsoid).
    pub crown_center: [f32; 3],
    pub crown_radii: [f32; 3],
    pub attraction_points: usize,
    /// Segment length D.
    pub step_length: f32,
    /// Radius of influence d_i (use f32::INFINITY for global).
    pub influence_radius: f32,
    /// Kill distance d_k.
    pub kill_distance: f32,
    /// Tropism vector added to growth direction (e.g. slight
    /// upward bias), weighted before normalisation.
    pub tropism: [f32; 3],
    pub max_iterations: usize,
    pub max_nodes: usize,
    /// Pipe-model exponent n in [2, 3].
    pub pipe_exponent: f32,
    pub tip_radius: f32,
    pub leaf_scale: f32,
    /// Leaves are emitted at terminal nodes (no children).
    pub leaves_at_tips: bool,
}

impl Default for ColonizationParams {
    fn default() -> Self {
        Self {
            crown_center: [0.0, 3.2, 0.0],
            crown_radii: [1.6, 1.4, 1.6],
            attraction_points: 1200,
            step_length: 0.18,
            influence_radius: 1.2,
            kill_distance: 0.22,
            tropism: [0.0, 0.15, 0.0],
            max_iterations: 400,
            max_nodes: 20_000,
            pipe_exponent: 2.5,
            tip_radius: 0.012,
            leaf_scale: 0.35,
            leaves_at_tips: true,
        }
    }
}

/// Grow a tree by space colonization (Runions et al. 2007).
/// The trunk starts at the origin and grows toward the crown
/// envelope; attraction points are seeded inside the
/// ellipsoid, deterministically.
pub fn grow_space_colonization(
    params: &ColonizationParams,
    seed: u64,
) -> Result<Skeleton, GrowthError> {
    let scalars = [
        params.step_length,
        params.kill_distance,
        params.pipe_exponent,
        params.tip_radius,
        params.leaf_scale,
    ];
    if scalars.iter().any(|v| !v.is_finite())
        || params.crown_center.iter().any(|v| !v.is_finite())
        || params.crown_radii.iter().any(|v| !v.is_finite())
        || params.tropism.iter().any(|v| !v.is_finite())
    {
        return Err(GrowthError::NonFinite);
    }
    if params.step_length <= 0.0
        || params.kill_distance <= 0.0
        || params.attraction_points == 0
        || params.crown_radii.iter().any(|v| *v <= 0.0)
        || !(2.0..=3.0).contains(&params.pipe_exponent)
        || params.tip_radius <= 0.0
        || params.max_nodes < 2
    {
        return Err(GrowthError::BadParameter);
    }
    if params.attraction_points > 200_000 || params.max_nodes > 200_000 {
        return Err(GrowthError::TooLarge);
    }
    let mut rng = GrowthRng::new(seed);
    // Rejection-sample attraction points in the ellipsoid.
    let mut points: Vec<[f32; 3]> = Vec::with_capacity(params.attraction_points);
    while points.len() < params.attraction_points {
        let p = [
            rng.range(-1.0, 1.0),
            rng.range(-1.0, 1.0),
            rng.range(-1.0, 1.0),
        ];
        if dot(p, p) <= 1.0 {
            points.push([
                params.crown_center[0] + p[0] * params.crown_radii[0],
                params.crown_center[1] + p[1] * params.crown_radii[1],
                params.crown_center[2] + p[2] * params.crown_radii[2],
            ]);
        }
    }

    let mut skeleton = Skeleton::default();
    skeleton.nodes.push(SkeletonNode {
        position: [0.0, 0.0, 0.0],
        parent: None,
        radius: params.tip_radius,
        depth: 0,
    });

    let mut child_counts: Vec<usize> = vec![0];
    for _ in 0..params.max_iterations {
        if points.is_empty() || skeleton.nodes.len() >= params.max_nodes {
            break;
        }
        // Each attraction point influences its closest node.
        let mut influence: HashMap<usize, [f32; 3]> = HashMap::new();
        let mut influenced_any = false;
        for point in &points {
            let mut best: Option<(usize, f32)> = None;
            for (i, node) in skeleton.nodes.iter().enumerate() {
                let d = len(sub(*point, node.position));
                if best.map(|(_, bd)| d < bd).unwrap_or(true) {
                    best = Some((i, d));
                }
            }
            if let Some((i, d)) = best {
                if d <= params.influence_radius && d > 1e-9 {
                    let dir = scale(sub(*point, skeleton.nodes[i].position), 1.0 / d);
                    let entry = influence.entry(i).or_insert([0.0; 3]);
                    *entry = add(*entry, dir);
                    influenced_any = true;
                }
            }
        }
        if !influenced_any {
            // Trunk has not reached the crown yet: grow
            // straight toward the crown centre (the paper's
            // initial trunk phase).
            let tip = skeleton.nodes.len() - 1;
            let to_crown = sub(params.crown_center, skeleton.nodes[tip].position);
            if len(to_crown) < params.step_length {
                break;
            }
            let dir = normalize(add(normalize(to_crown), params.tropism));
            let pos = add(skeleton.nodes[tip].position, scale(dir, params.step_length));
            let depth = skeleton.nodes[tip].depth;
            skeleton.nodes.push(SkeletonNode {
                position: pos,
                parent: Some(tip),
                radius: params.tip_radius,
                depth,
            });
            child_counts[tip] += 1;
            child_counts.push(0);
            continue;
        }
        // Grow one segment from every influenced node. Sort
        // indices so growth order is deterministic regardless
        // of hash iteration order.
        let mut growers: Vec<usize> = influence.keys().copied().collect();
        growers.sort_unstable();
        let mut grew = false;
        for i in growers {
            if skeleton.nodes.len() >= params.max_nodes {
                break;
            }
            let dir = normalize(add(normalize(influence[&i]), params.tropism));
            let pos = add(skeleton.nodes[i].position, scale(dir, params.step_length));
            // Branching depth: depth increments when a node
            // gains a second child.
            let child_count = child_counts[i];
            let depth = if child_count >= 1 {
                skeleton.nodes[i].depth + 1
            } else {
                skeleton.nodes[i].depth
            };
            skeleton.nodes.push(SkeletonNode {
                position: pos,
                parent: Some(i),
                radius: params.tip_radius,
                depth,
            });
            child_counts[i] += 1;
            child_counts.push(0);
            grew = true;
        }
        if !grew {
            break;
        }
        // Kill attraction points within kill distance of any node.
        points.retain(|point| {
            skeleton
                .nodes
                .iter()
                .all(|n| len(sub(*point, n.position)) > params.kill_distance)
        });
    }

    apply_pipe_model(&mut skeleton, params.pipe_exponent, params.tip_radius);

    if params.leaves_at_tips {
        let mut has_child = vec![false; skeleton.nodes.len()];
        for node in &skeleton.nodes {
            if let Some(p) = node.parent {
                has_child[p] = true;
            }
        }
        let mut leaf_rng = GrowthRng::new(seed ^ 0x51_7C_C1_B7_27_22_0A_95);
        for (i, node) in skeleton.nodes.iter().enumerate() {
            if !has_child[i] && i != 0 {
                let dir = node
                    .parent
                    .map(|p| normalize(sub(node.position, skeleton.nodes[p].position)))
                    .unwrap_or([0.0, 1.0, 0.0]);
                skeleton.leaves.push(LeafInstance {
                    position: node.position,
                    direction: dir,
                    scale: params.leaf_scale,
                    seed: leaf_rng.next_u64() as u32,
                });
            }
        }
    }
    Ok(skeleton)
}

/// Pipe model radii, computed tip-to-root:
/// r_parent^n = sum over children of r_child^n, with tips at
/// `tip_radius`. Nodes are stored parent-before-child by
/// both generators, so a reverse pass is a valid order.
pub fn apply_pipe_model(skeleton: &mut Skeleton, exponent: f32, tip_radius: f32) {
    let n = exponent.clamp(1.0, 4.0);
    for node in &mut skeleton.nodes {
        node.radius = tip_radius;
    }
    let mut acc = vec![0.0f32; skeleton.nodes.len()];
    for i in (0..skeleton.nodes.len()).rev() {
        let own = if acc[i] > 0.0 {
            acc[i].powf(1.0 / n)
        } else {
            tip_radius
        };
        skeleton.nodes[i].radius = own.max(tip_radius);
        if let Some(p) = skeleton.nodes[i].parent {
            acc[p] += skeleton.nodes[i].radius.powf(n);
        }
    }
}

// ---------- Branch mesh ----------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BranchMesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// (u around circumference, v along branch in metres).
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}

/// Generalised cylinders along every skeleton segment, with
/// parallel-transport frames to minimise twist (Runions et
/// al. use the same frame idea). Each segment is its own
/// tube (junctions overlap, standard for foliage LODs);
/// ring radius interpolates parent->node radius.
pub fn build_branch_mesh(
    skeleton: &Skeleton,
    radial_segments: usize,
) -> Result<BranchMesh, GrowthError> {
    if !(3..=32).contains(&radial_segments) {
        return Err(GrowthError::BadParameter);
    }
    let mut mesh = BranchMesh::default();
    // Cumulative length per node for the v coordinate.
    let mut length_at = vec![0.0f32; skeleton.nodes.len()];
    for (i, node) in skeleton.nodes.iter().enumerate() {
        if let Some(p) = node.parent {
            length_at[i] = length_at[p] + len(sub(node.position, skeleton.nodes[p].position));
        }
    }
    for (parent_idx, node_idx) in skeleton.segments() {
        let a = skeleton.nodes[parent_idx];
        let b = skeleton.nodes[node_idx];
        let axis = normalize(sub(b.position, a.position));
        // Initial frame: any vector not parallel to the axis.
        let seed_vec = if axis[1].abs() < 0.9 {
            [0.0, 1.0, 0.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        let mut normal = normalize(sub(seed_vec, scale(axis, dot(seed_vec, axis))));
        let binormal = cross(axis, normal);
        // Parallel transport from the grandparent segment
        // direction when available: rotate the frame by the
        // rotation that takes the old axis to the new axis.
        if let Some(gp) = a.parent {
            let prev_axis = normalize(sub(a.position, skeleton.nodes[gp].position));
            let rot_axis = cross(prev_axis, axis);
            if len(rot_axis) > 1e-6 {
                let angle = dot(prev_axis, axis).clamp(-1.0, 1.0).acos();
                normal = normalize(rotate(normal, normalize(rot_axis), angle));
                // Re-orthogonalise against the axis.
                normal = normalize(sub(normal, scale(axis, dot(normal, axis))));
            }
        }
        let binormal = if len(binormal) < 1e-6 {
            cross(axis, normal)
        } else {
            cross(axis, normal)
        };
        let base = mesh.positions.len() as u32;
        for (ring, (center, radius, v)) in [
            (a.position, a.radius, length_at[parent_idx]),
            (b.position, b.radius, length_at[node_idx]),
        ]
        .iter()
        .enumerate()
        {
            let _ = ring;
            for s in 0..=radial_segments {
                let theta = s as f32 / radial_segments as f32 * 2.0 * std::f32::consts::PI;
                let dir = add(scale(normal, theta.cos()), scale(binormal, theta.sin()));
                mesh.positions.push(add(*center, scale(dir, *radius)));
                mesh.normals.push(dir);
                mesh.uvs.push([s as f32 / radial_segments as f32, *v]);
            }
        }
        let ring = (radial_segments + 1) as u32;
        for s in 0..radial_segments as u32 {
            let (a0, a1) = (base + s, base + s + 1);
            let (b0, b1) = (base + ring + s, base + ring + s + 1);
            mesh.indices.extend_from_slice(&[a0, b0, a1, a1, b0, b1]);
        }
    }
    Ok(mesh)
}
