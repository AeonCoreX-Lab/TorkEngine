//! GPU buffer layout: element stride, alignment, growth policy,
//! and the element encoding contract.

use crate::error::VramError;

/// Layout of one mirrored GPU buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BufferLayout {
    /// Bytes per element (e.g. 64 for a mat4 instance transform,
    /// 48 for a std430 skinning bone, 16 for a vec4).
    pub stride: usize,
    /// Required element alignment in bytes (power of two). The
    /// stride must be a multiple of it so every element offset
    /// stays aligned.
    pub alignment: usize,
    /// Elements allocated up front. Growth doubles from here.
    pub initial_capacity: usize,
    /// Dirty ranges separated by at most this many clean bytes
    /// are coalesced into one upload copy. Coalescing trades a
    /// few wasted bytes for fewer copy commands; 0 coalesces
    /// only overlapping/adjacent ranges.
    pub merge_gap_bytes: usize,
}

impl BufferLayout {
    pub fn new(stride: usize, alignment: usize, initial_capacity: usize) -> Self {
        BufferLayout {
            stride,
            alignment,
            initial_capacity,
            merge_gap_bytes: 64,
        }
    }

    pub fn with_merge_gap(mut self, merge_gap_bytes: usize) -> Self {
        self.merge_gap_bytes = merge_gap_bytes;
        self
    }

    pub fn validate(&self) -> Result<(), VramError> {
        if self.stride == 0 {
            return Err(VramError::ZeroStride);
        }
        if self.alignment == 0 || !self.alignment.is_power_of_two() {
            return Err(VramError::BadAlignment {
                alignment: self.alignment,
            });
        }
        if self.stride % self.alignment != 0 {
            return Err(VramError::StrideNotAligned {
                stride: self.stride,
                alignment: self.alignment,
            });
        }
        Ok(())
    }

    /// Capacity needed to hold `count` elements given the current
    /// capacity: unchanged if it fits, otherwise the next power of
    /// two at or above `count` (never below the initial capacity).
    /// Doubling keeps growth amortised and reallocations rare;
    /// the mirror never shrinks capacity on its own.
    pub fn capacity_for(&self, count: usize, current: usize) -> Result<usize, VramError> {
        if count <= current {
            return Ok(current);
        }
        let want = count.max(self.initial_capacity).max(1);
        want.checked_next_power_of_two().ok_or(VramError::Overflow)
    }

    pub fn byte_len(&self, elements: usize) -> Result<usize, VramError> {
        elements.checked_mul(self.stride).ok_or(VramError::Overflow)
    }
}

/// A value that can be encoded into a GPU buffer element.
/// Encoding is explicit little-endian field packing — never a
/// raw struct transmute — so padding and endianness are the
/// author's stated layout, matching the shader's.
pub trait GpuElement {
    const STRIDE: usize;
    fn encode(&self, dst: &mut [u8]);
}

impl<const N: usize> GpuElement for [f32; N] {
    const STRIDE: usize = N * 4;
    fn encode(&self, dst: &mut [u8]) {
        for (i, v) in self.iter().enumerate() {
            dst[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
    }
}

impl<const N: usize> GpuElement for [u32; N] {
    const STRIDE: usize = N * 4;
    fn encode(&self, dst: &mut [u8]) {
        for (i, v) in self.iter().enumerate() {
            dst[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
    }
}

impl GpuElement for f32 {
    const STRIDE: usize = 4;
    fn encode(&self, dst: &mut [u8]) {
        dst[..4].copy_from_slice(&self.to_le_bytes());
    }
}

impl GpuElement for u32 {
    const STRIDE: usize = 4;
    fn encode(&self, dst: &mut [u8]) {
        dst[..4].copy_from_slice(&self.to_le_bytes());
    }
}
