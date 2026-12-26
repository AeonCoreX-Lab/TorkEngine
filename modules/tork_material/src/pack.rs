//! Packing parameters into a uniform-buffer byte block.
//!
//! Layout follows the GLSL **std140** rules for a struct of scalars and
//! vectors, which is also a safe subset for Vulkan/D3D constant buffers
//! with matching declarations:
//!
//! | Type | Alignment | Size |
//! |---|---|---|
//! | float / int / bool | 4 | 4 (bool stored as `u32` 0/1) |
//! | vec2 | 8 | 8 |
//! | vec3 | 16 | 12 |
//! | vec4 / colour | 16 | 16 |
//!
//! Fields are laid out in definition order, each at the next offset
//! satisfying its alignment (so a `vec3` never straddles a 16-byte
//! boundary, and a scalar after a `vec3` packs into its tail padding).
//! The whole block size is rounded up to a multiple of 16. All values
//! are little-endian. Padding bytes are zero.
//!
//! This is "std140-ish" in one respect: arrays and nested structs are
//! not supported, so their extra std140 rules (array stride 16, struct
//! alignment 16) never arise. Declare the shader block with exactly
//! these field types in exactly this order.

use crate::value::ParamValue;

/// Layout of one packed field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldLayout {
    pub name: String,
    pub offset: usize,
    pub size: usize,
    pub alignment: usize,
}

/// A packed uniform block plus its field layout and the collection
/// generation it was packed from (so the renderer can skip re-upload
/// when the generation has not moved).
#[derive(Debug, Clone, PartialEq)]
pub struct PackedBuffer {
    pub bytes: Vec<u8>,
    pub layout: Vec<FieldLayout>,
    pub generation: u64,
}

impl PackedBuffer {
    pub fn field(&self, name: &str) -> Option<&FieldLayout> {
        self.layout.iter().find(|f| f.name == name)
    }
    /// Read back a float at a field's offset (debugging/tests).
    pub fn read_f32(&self, name: &str) -> Option<f32> {
        let f = self.field(name)?;
        let bytes: [u8; 4] = self.bytes.get(f.offset..f.offset + 4)?.try_into().ok()?;
        Some(f32::from_le_bytes(bytes))
    }
}

fn align_up(offset: usize, alignment: usize) -> usize {
    offset.div_ceil(alignment) * alignment
}

fn type_layout(value: &ParamValue) -> (usize, usize) {
    // (alignment, size)
    match value {
        ParamValue::Float(_) | ParamValue::Int(_) | ParamValue::Bool(_) => (4, 4),
        ParamValue::Vec2(_) => (8, 8),
        ParamValue::Vec3(_) => (16, 12),
        ParamValue::Vec4(_) | ParamValue::Colour(_) => (16, 16),
    }
}

/// Pack ordered `(name, value)` pairs into a uniform block.
pub fn pack_parameters(params: &[(String, ParamValue)], generation: u64) -> PackedBuffer {
    let mut layout = Vec::with_capacity(params.len());
    let mut offset = 0usize;
    for (name, value) in params {
        let (alignment, size) = type_layout(value);
        offset = align_up(offset, alignment);
        layout.push(FieldLayout { name: name.clone(), offset, size, alignment });
        offset += size;
    }
    let total = align_up(offset, 16);
    let mut bytes = vec![0u8; total];
    for ((_, value), field) in params.iter().zip(&layout) {
        write_value(&mut bytes[field.offset..field.offset + field.size], value);
    }
    PackedBuffer { bytes, layout, generation }
}

fn write_value(dst: &mut [u8], value: &ParamValue) {
    let mut put_f32 = |i: usize, v: f32| {
        dst[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    };
    match value {
        ParamValue::Float(v) => put_f32(0, *v),
        ParamValue::Vec2(v) => {
            put_f32(0, v[0]);
            put_f32(1, v[1]);
        }
        ParamValue::Vec3(v) => {
            put_f32(0, v[0]);
            put_f32(1, v[1]);
            put_f32(2, v[2]);
        }
        ParamValue::Vec4(v) | ParamValue::Colour(v) => {
            for (i, c) in v.iter().enumerate() {
                put_f32(i, *c);
            }
        }
        ParamValue::Bool(b) => {
            dst[0..4].copy_from_slice(&(*b as u32).to_le_bytes());
        }
        ParamValue::Int(v) => {
            dst[0..4].copy_from_slice(&v.to_le_bytes());
        }
    }
}
