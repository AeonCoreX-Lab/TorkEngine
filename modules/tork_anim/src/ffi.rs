//! ozz-animation FFI (feature `ozz`, opt-in, never default).
//!
//! ozz is C++17 with no C API, so this binds to TorkEngine's own
//! shim (`include/tork_ozz_shim.h` / `shim/tork_ozz_shim.cc`),
//! compiled by `build.rs` against the pinned ozz 0.17.0 install
//! in `$TORK_OZZ_DIR` (FBX off; see README). All entry points are
//! batched: one crossing samples/blends/IKs the whole batch.

use crate::math::{Quat, Vec3};
use std::ffi::{c_char, c_int, CString};
use std::path::Path;
use std::ptr;

#[repr(C)]
struct TorkOzzAsset {
    _private: [u8; 0],
}

extern "C" {
    fn tork_ozz_load(
        skeleton_path: *const c_char,
        anim_path: *const c_char,
        out: *mut *mut TorkOzzAsset,
    ) -> c_int;
    fn tork_ozz_destroy(asset: *mut TorkOzzAsset);
    fn tork_ozz_joint_count(asset: *const TorkOzzAsset) -> i32;
    fn tork_ozz_duration(asset: *const TorkOzzAsset) -> f32;
    fn tork_ozz_sample_batch(
        asset: *mut TorkOzzAsset,
        ratios: *const f32,
        blend_ratios: *const f32,
        blend_weights: *const f32,
        count: i32,
        out_matrices: *mut f32,
    ) -> c_int;
    fn tork_ozz_ik_two_bone_batch(
        start_matrices: *const f32,
        mid_matrices: *const f32,
        end_matrices: *const f32,
        targets: *const f32,
        poles: *const f32,
        weights: *const f32,
        softens: *const f32,
        twists: *const f32,
        count: i32,
        out_corrections: *mut f32,
    ) -> c_int;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OzzError(pub i32);

impl std::fmt::Display for OzzError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ozz shim error (code {})", self.0)
    }
}
impl std::error::Error for OzzError {}

fn check(code: c_int) -> Result<(), OzzError> {
    if code == 0 {
        Ok(())
    } else {
        Err(OzzError(code))
    }
}

/// A loaded ozz skeleton (+ optional animation). Not `Sync`:
/// sampling reuses internal scratch/context.
pub struct OzzAsset {
    handle: *mut TorkOzzAsset,
    joints: usize,
}

unsafe impl Send for OzzAsset {}

impl OzzAsset {
    /// Load ozz archive files produced by the offline tools
    /// (gltf2ozz etc., FBX pipeline off). `anim` may be `None`
    /// for rest-pose sampling.
    pub fn load(skeleton: &Path, anim: Option<&Path>) -> Result<OzzAsset, OzzError> {
        let skel_c = CString::new(skeleton.to_string_lossy().as_bytes())
            .map_err(|_| OzzError(-1))?;
        let anim_c = match anim {
            Some(p) => Some(
                CString::new(p.to_string_lossy().as_bytes()).map_err(|_| OzzError(-1))?,
            ),
            None => None,
        };
        unsafe {
            let mut handle: *mut TorkOzzAsset = ptr::null_mut();
            check(tork_ozz_load(
                skel_c.as_ptr(),
                anim_c.as_ref().map_or(ptr::null(), |c| c.as_ptr()),
                &mut handle,
            ))?;
            if handle.is_null() {
                return Err(OzzError(-2));
            }
            let joints = tork_ozz_joint_count(handle).max(0) as usize;
            Ok(OzzAsset { handle, joints })
        }
    }

    pub fn joint_count(&self) -> usize {
        self.joints
    }

    /// Animation duration in seconds (0 if none loaded).
    pub fn duration(&self) -> f32 {
        unsafe { tork_ozz_duration(self.handle) }
    }

    /// Sample `ratios.len()` instances in one FFI crossing.
    /// `blend` optionally gives (second ratios, weights) sampled
    /// from the same animation and blended in the shim.
    /// `out` is instance-major model-space matrices:
    /// `out[instance * joint_count + joint]`.
    pub fn sample_batch(
        &mut self,
        ratios: &[f32],
        blend: Option<(&[f32], &[f32])>,
        out: &mut [[f32; 16]],
    ) -> Result<usize, OzzError> {
        if self.joints == 0 {
            return Ok(0);
        }
        let count = ratios.len().min(out.len() / self.joints);
        let (blend_ratios, blend_weights) = match blend {
            Some((r, w)) if r.len() >= count && w.len() >= count => {
                (r.as_ptr(), w.as_ptr())
            }
            _ => (ptr::null(), ptr::null()),
        };
        unsafe {
            check(tork_ozz_sample_batch(
                self.handle,
                ratios.as_ptr(),
                blend_ratios,
                blend_weights,
                count as i32,
                out.as_mut_ptr() as *mut f32,
            ))?;
        }
        Ok(count)
    }
}

impl Drop for OzzAsset {
    fn drop(&mut self) {
        unsafe { tork_ozz_destroy(self.handle) }
    }
}

/// One two-bone IK chain for the batched ozz IK call.
#[derive(Clone, Copy, Debug)]
pub struct OzzIkChain {
    pub start: [f32; 16],
    pub mid: [f32; 16],
    pub end: [f32; 16],
    pub target: Vec3,
    pub pole: Vec3,
    pub weight: f32,
    pub soften: f32,
    pub twist: f32,
}

/// Solve every chain in one FFI crossing. Returns (start, mid)
/// model-space correction quaternions per chain.
pub fn ik_two_bone_batch(chains: &[OzzIkChain]) -> Result<Vec<(Quat, Quat)>, OzzError> {
    if chains.is_empty() {
        return Ok(Vec::new());
    }
    let n = chains.len();
    let mut starts = Vec::with_capacity(n * 16);
    let mut mids = Vec::with_capacity(n * 16);
    let mut ends = Vec::with_capacity(n * 16);
    let mut targets = Vec::with_capacity(n * 3);
    let mut poles = Vec::with_capacity(n * 3);
    let mut weights = Vec::with_capacity(n);
    let mut softens = Vec::with_capacity(n);
    let mut twists = Vec::with_capacity(n);
    for c in chains {
        starts.extend_from_slice(&c.start);
        mids.extend_from_slice(&c.mid);
        ends.extend_from_slice(&c.end);
        targets.extend_from_slice(&[c.target.x, c.target.y, c.target.z]);
        poles.extend_from_slice(&[c.pole.x, c.pole.y, c.pole.z]);
        weights.push(c.weight);
        softens.push(c.soften);
        twists.push(c.twist);
    }
    let mut corrections = vec![0.0f32; n * 8];
    unsafe {
        check(tork_ozz_ik_two_bone_batch(
            starts.as_ptr(),
            mids.as_ptr(),
            ends.as_ptr(),
            targets.as_ptr(),
            poles.as_ptr(),
            weights.as_ptr(),
            softens.as_ptr(),
            twists.as_ptr(),
            n as i32,
            corrections.as_mut_ptr(),
        ))?;
    }
    Ok((0..n)
        .map(|i| {
            let c = &corrections[i * 8..i * 8 + 8];
            (
                Quat { x: c[0], y: c[1], z: c[2], w: c[3] }.normalized(),
                Quat { x: c[4], y: c[5], z: c[6], w: c[7] }.normalized(),
            )
        })
        .collect())
}
