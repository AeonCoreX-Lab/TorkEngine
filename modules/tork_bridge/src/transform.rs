//! Transform packing: position + quaternion + scale as one contiguous
//! `f32` array.
//!
//! Layout per transform (10 floats, no padding, no per-entity struct
//! chasing on the receiving side):
//!
//! ```text
//! [ px py pz | qx qy qz qw | sx sy sz ]
//! ```
//!
//! A C/C++ backend reads the batch as a flat `const float*` with
//! stride [`Transform::FLOATS`] and can hand it straight to SIMD or
//! GPU upload code. Quaternion order is xyzw; the bridge does not
//! normalise or validate finiteness — that is the producer's contract,
//! stated here so nobody assumes a check that is not performed.

/// One entity transform. `#[repr(C)]`, 40 bytes.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct Transform {
    pub position: [f32; 3],
    /// Quaternion, xyzw order.
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
}

impl Transform {
    /// Floats per packed transform: 3 (pos) + 4 (quat) + 3 (scale).
    pub const FLOATS: usize = 10;

    pub const IDENTITY: Transform = Transform {
        position: [0.0, 0.0, 0.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0, 1.0, 1.0],
    };

    pub fn new(position: [f32; 3], rotation: [f32; 4], scale: [f32; 3]) -> Self {
        Self { position, rotation, scale }
    }

    /// Write this transform into `dst[..10]`. Panics if `dst` is
    /// shorter than [`Transform::FLOATS`] (a programming error, like
    /// slice indexing).
    pub fn pack_into(&self, dst: &mut [f32]) {
        dst[0..3].copy_from_slice(&self.position);
        dst[3..7].copy_from_slice(&self.rotation);
        dst[7..10].copy_from_slice(&self.scale);
    }

    /// Read a transform back from `src[..10]`.
    pub fn unpack(src: &[f32]) -> Transform {
        Transform {
            position: [src[0], src[1], src[2]],
            rotation: [src[3], src[4], src[5], src[6]],
            scale: [src[7], src[8], src[9]],
        }
    }
}

impl Default for Transform {
    fn default() -> Self {
        Transform::IDENTITY
    }
}

/// Pack `src` into the front of `dst`. Returns the number of floats
/// written, or `None` if `dst` cannot hold the whole batch (nothing
/// is written in that case, so a failed pack never leaves a torn
/// batch behind).
pub fn pack_transforms(src: &[Transform], dst: &mut [f32]) -> Option<usize> {
    let needed = src.len() * Transform::FLOATS;
    if dst.len() < needed {
        return None;
    }
    for (i, t) in src.iter().enumerate() {
        t.pack_into(&mut dst[i * Transform::FLOATS..(i + 1) * Transform::FLOATS]);
    }
    Some(needed)
}

/// Append `src` packed onto `dst`, reusing its existing capacity.
/// This is the per-frame path: after the first frame has grown `dst`
/// to the working set, later frames write into the same allocation.
pub fn pack_transforms_append(src: &[Transform], dst: &mut Vec<f32>) {
    dst.reserve(src.len() * Transform::FLOATS);
    for t in src {
        dst.extend_from_slice(&t.position);
        dst.extend_from_slice(&t.rotation);
        dst.extend_from_slice(&t.scale);
    }
}

/// Number of whole transforms in a packed float slice.
pub fn packed_count(floats: &[f32]) -> usize {
    floats.len() / Transform::FLOATS
}
