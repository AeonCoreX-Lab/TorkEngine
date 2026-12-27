//! Back-to-front depth sorting for alpha-blended particles.
//!
//! Transparent particles must be drawn farthest-first or nearer
//! ones get incorrectly overdrawn (the painter's-algorithm
//! ordering every particle renderer applies; additive blending
//! does not need it). Sorting produces an index list rather
//! than permuting the simulation arrays, so simulation order —
//! and therefore determinism and swap-remove behaviour — is
//! untouched; the renderer (or the GPU buffer packer) walks
//! particles in index order. Ties break by particle index, so
//! the order is fully deterministic for a given state.

/// Fill `out` with particle indices sorted farthest-from-camera
/// first (squared distance, descending; index ascending on
/// ties). Allocates a key scratch; use
/// `sorted_indices_with_scratch` per frame.
pub fn sorted_indices(positions: &[[f32; 3]], camera: [f32; 3], out: &mut Vec<u32>) {
    let mut scratch = Vec::new();
    sorted_indices_with_scratch(positions, camera, out, &mut scratch);
}

/// As `sorted_indices`, reusing caller-owned key scratch so
/// per-frame sorting allocates nothing once both buffers have
/// grown to the alive count. Distances are computed once into
/// sortable integer keys (decorate-sort-undecorate) instead of
/// being recomputed per comparison.
pub fn sorted_indices_with_scratch(
    positions: &[[f32; 3]],
    camera: [f32; 3],
    out: &mut Vec<u32>,
    scratch: &mut Vec<(u32, u32)>,
) {
    scratch.clear();
    scratch.extend(positions.iter().enumerate().map(|(i, p)| {
        let d = [p[0] - camera[0], p[1] - camera[1], p[2] - camera[2]];
        let dist2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
        // Monotonic f32->u32 bit transform, inverted so plain
        // ascending tuple order is distance-descending, then
        // index-ascending on ties.
        let bits = dist2.to_bits();
        let ordered = if bits >> 31 != 0 {
            !bits
        } else {
            bits | 0x8000_0000
        };
        (!ordered, i as u32)
    }));
    scratch.sort_unstable();
    out.clear();
    out.extend(scratch.iter().map(|&(_, i)| i));
}
