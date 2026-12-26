//! Visibility-buffer ID packing.
//!
//! A visibility buffer stores, per pixel, which instance and which
//! triangle of that instance won the depth test; shading then runs
//! as a compute pass over visible pixels only. Two packings:
//!
//! - **64-bit** ([`VisId::pack64`]): 32-bit instance ID in the high
//!   half, 32-bit triangle ID in the low half. No range limits
//!   beyond `u32`; needs a 64-bit (or 2x32-bit) render target.
//! - **32-bit** ([`VisId::pack32`]): 20-bit instance ID (about one
//!   million instances) over a 12-bit triangle ID (4096 triangles
//!   per instance) in a single 32-bit target. Out-of-range IDs
//!   return `None` instead of silently truncating.
//!
//! The all-ones value is reserved as background (no geometry) in
//! both packings, so the maximum instance ID is never a real object.

/// Background sentinel for the 64-bit packing.
pub const BACKGROUND_64: u64 = u64::MAX;
/// Background sentinel for the 32-bit packing.
pub const BACKGROUND_32: u32 = u32::MAX;

/// Instance/triangle pair identifying one visible triangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VisId {
    pub instance: u32,
    pub triangle: u32,
}

/// Bits for the instance ID in the 32-bit packing.
pub const INSTANCE_BITS_32: u32 = 20;
/// Bits for the triangle ID in the 32-bit packing.
pub const TRIANGLE_BITS_32: u32 = 32 - INSTANCE_BITS_32;

impl VisId {
    pub fn new(instance: u32, triangle: u32) -> VisId {
        VisId { instance, triangle }
    }

    /// Pack into 64 bits: `instance << 32 | triangle`.
    pub fn pack64(self) -> u64 {
        ((self.instance as u64) << 32) | (self.triangle as u64)
    }

    /// Unpack a 64-bit visibility ID. [`BACKGROUND_64`] unpacks to
    /// `(u32::MAX, u32::MAX)`; check [`VisId::is_background64`]
    /// first if background pixels are possible.
    pub fn unpack64(packed: u64) -> VisId {
        VisId {
            instance: (packed >> 32) as u32,
            triangle: (packed & 0xFFFF_FFFF) as u32,
        }
    }

    pub fn is_background64(packed: u64) -> bool {
        packed == BACKGROUND_64
    }

    /// Pack into 32 bits (20-bit instance, 12-bit triangle).
    /// Returns `None` if either ID exceeds its field, or if the
    /// result would collide with [`BACKGROUND_32`].
    pub fn pack32(self) -> Option<u32> {
        if self.instance >= (1 << INSTANCE_BITS_32) || self.triangle >= (1 << TRIANGLE_BITS_32) {
            return None;
        }
        let packed = (self.instance << TRIANGLE_BITS_32) | self.triangle;
        if packed == BACKGROUND_32 {
            None
        } else {
            Some(packed)
        }
    }

    /// Unpack a 32-bit visibility ID.
    pub fn unpack32(packed: u32) -> VisId {
        VisId {
            instance: packed >> TRIANGLE_BITS_32,
            triangle: packed & ((1 << TRIANGLE_BITS_32) - 1),
        }
    }

    pub fn is_background32(packed: u32) -> bool {
        packed == BACKGROUND_32
    }

    /// Largest instance ID representable in the 32-bit packing.
    pub fn max_instance32() -> u32 {
        (1 << INSTANCE_BITS_32) - 1
    }

    /// Largest triangle ID representable in the 32-bit packing.
    pub fn max_triangle32() -> u32 {
        (1 << TRIANGLE_BITS_32) - 1
    }
}
