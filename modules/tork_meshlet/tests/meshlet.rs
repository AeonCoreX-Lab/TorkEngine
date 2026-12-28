use proptest::prelude::*;
use tork_meshlet::*;

/// Grid mesh in the z=0 plane, CCW seen from +z.
fn grid(n: usize) -> (Vec<u32>, Vec<[f32; 3]>) {
    let mut pos = Vec::new();
    for y in 0..=n {
        for x in 0..=n {
            pos.push([x as f32, y as f32, 0.0]);
        }
    }
    let mut idx = Vec::new();
    let w = (n + 1) as u32;
    for y in 0..n as u32 {
        for x in 0..n as u32 {
            let a = y * w + x;
            idx.extend([a, a + 1, a + w, a + 1, a + w + 1, a + w]);
        }
    }
    (idx, pos)
}

fn sorted_tris(indices: &[u32]) -> Vec<[u32; 3]> {
    let mut tris: Vec<[u32; 3]> = indices
        .chunks_exact(3)
        .map(|t| {
            let mut t = [t[0], t[1], t[2]];
            t.sort();
            t
        })
        .collect();
    tris.sort();
    tris
}

#[test]
fn partition_preserves_every_triangle() {
    let (idx, pos) = grid(16);
    let set = build_meshlets(&idx, &pos, BuildOptions::default()).unwrap();
    assert!(set.meshlets.len() > 1);
    assert_eq!(set.triangle_count(), idx.len() / 3);
    assert_eq!(sorted_tris(&set.expand_indices()), sorted_tris(&idx));
}

#[test]
fn limits_and_bounds_hold() {
    let (idx, pos) = grid(20);
    let opts = BuildOptions { max_vertices: 32, max_triangles: 64, cone_weight: 0.5 };
    let set = build_meshlets(&idx, &pos, opts).unwrap();
    for m in &set.meshlets {
        assert!(m.vertex_count as usize <= opts.max_vertices);
        assert!(m.triangle_count as usize <= opts.max_triangles);
        for &v in &set.vertices
            [m.vertex_offset as usize..(m.vertex_offset + m.vertex_count) as usize]
        {
            let p = pos[v as usize];
            let d = ((p[0] - m.bounds.center[0]).powi(2)
                + (p[1] - m.bounds.center[1]).powi(2)
                + (p[2] - m.bounds.center[2]).powi(2))
            .sqrt();
            assert!(d <= m.bounds.radius + 1e-4, "vertex outside bounds sphere");
        }
    }
}

#[test]
fn rejects_bad_input() {
    let (idx, pos) = grid(2);
    assert_eq!(
        build_meshlets(&idx[..2], &pos, BuildOptions::default()).unwrap_err(),
        BuildError::IndicesNotMultipleOf3
    );
    assert_eq!(
        build_meshlets(&[0, 1, 999], &pos, BuildOptions::default()).unwrap_err(),
        BuildError::IndexOutOfRange
    );
    assert_eq!(
        build_meshlets(
            &idx,
            &pos,
            BuildOptions { max_triangles: 63, ..Default::default() }
        )
        .unwrap_err(),
        BuildError::BadLimits
    );
}

#[test]
fn frustum_and_cone_culling_are_conservative() {
    let (idx, pos) = grid(16);
    let set = build_meshlets(&idx, &pos, BuildOptions::default()).unwrap();
    // Unbounded frustum, camera in front (+z): nothing culled.
    let (vis, stats) = cull_meshlets(&set, &Frustum::unbounded(), [8.0, 8.0, 50.0], true);
    assert_eq!(vis.len(), set.meshlets.len());
    assert_eq!(stats.visible, set.meshlets.len());
    // Camera behind the plane: cone culling may drop meshlets, and
    // every dropped one must be cone-culled (frustum is unbounded).
    let (vis2, stats2) = cull_meshlets(&set, &Frustum::unbounded(), [8.0, 8.0, -50.0], true);
    assert_eq!(vis2.len() + stats2.cone_culled, set.meshlets.len());
    assert!(stats2.cone_culled > 0, "flat grid from behind should cone-cull");
    // Frustum entirely at x < -10: everything frustum-culled.
    let away = Frustum {
        planes: [Plane::new([-1.0, 0.0, 0.0], -10.0); 6],
    };
    let (vis3, stats3) = cull_meshlets(&set, &away, [8.0, 8.0, 50.0], true);
    assert!(vis3.is_empty());
    assert_eq!(stats3.frustum_culled, set.meshlets.len());
}

#[test]
fn indirect_commands_cover_visible_indices() {
    let (idx, pos) = grid(8);
    let set = build_meshlets(&idx, &pos, BuildOptions::default()).unwrap();
    let all: Vec<u32> = (0..set.meshlets.len() as u32).collect();
    let cmds = indirect_commands(&set, &all);
    let covered: u32 = cmds.iter().map(|c| c.index_count).sum();
    assert_eq!(covered as usize, set.expand_indices().len());
    for c in &cmds {
        assert_eq!(c.instance_count, 1);
        assert!(c.first_index + c.index_count <= covered);
    }
}

proptest! {
    /// Invariant: for any grid size and legal limits, meshlets are a
    /// partition of the input triangles and respect the limits.
    #[test]
    fn prop_partition_and_limits(
        n in 1usize..24,
        max_vertices in prop::sample::select(vec![16usize, 32, 64, 128]),
        max_triangles in prop::sample::select(vec![32usize, 64, 124, 256]),
    ) {
        let (idx, pos) = grid(n);
        let opts = BuildOptions { max_vertices, max_triangles, cone_weight: 0.5 };
        let set = build_meshlets(&idx, &pos, opts).unwrap();
        prop_assert_eq!(set.triangle_count(), idx.len() / 3);
        prop_assert_eq!(sorted_tris(&set.expand_indices()), sorted_tris(&idx));
        for m in &set.meshlets {
            prop_assert!(m.vertex_count as usize <= max_vertices);
            prop_assert!(m.triangle_count as usize <= max_triangles);
            prop_assert!(m.bounds.radius.is_finite() && m.bounds.radius >= 0.0);
        }
        // Conservative: unbounded frustum + cone off keeps everything.
        let (vis, _) = cull_meshlets(&set, &Frustum::unbounded(), [0.0, 0.0, 10.0], false);
        prop_assert_eq!(vis.len(), set.meshlets.len());
    }
}
