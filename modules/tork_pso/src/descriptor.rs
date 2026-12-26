//! Pipeline state descriptor: everything that makes two pipelines
//! different objects on the GPU, in a canonical, hashable form.
//!
//! The canonical encoding is a fixed-order, little-endian byte stream.
//! It is the single source of truth for both the stable cache key
//! ([`PsoDescriptor::key`]) and the on-disk manifest, so a descriptor
//! read back from disk hashes to exactly the key it was stored under.

use crate::error::{PsoError, Result};
use crate::hash::fnv1a_64;

/// Stable cache key for a descriptor. Wraps the 64-bit hash so it cannot
/// be confused with a shader id or a raw handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PsoKey(pub u64);

impl std::fmt::Display for PsoKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "pso:{:016x}", self.0)
    }
}

macro_rules! byte_enum {
    ($name:ident { $($variant:ident = $val:expr),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
        #[repr(u8)]
        pub enum $name {
            #[default]
            $($variant = $val),+
        }
        impl $name {
            fn to_byte(self) -> u8 { self as u8 }
            fn from_byte(b: u8) -> Result<Self> {
                match b {
                    $($val => Ok(Self::$variant),)+
                    other => Err(PsoError::CorruptDescriptor(
                        format!("{}: unknown discriminant {other}", stringify!($name)))),
                }
            }
        }
    };
}

byte_enum!(BlendFactor {
    Zero = 0, One = 1, SrcColor = 2, OneMinusSrcColor = 3,
    DstColor = 4, OneMinusDstColor = 5, SrcAlpha = 6,
    OneMinusSrcAlpha = 7, DstAlpha = 8, OneMinusDstAlpha = 9,
});
byte_enum!(BlendOp { Add = 0, Subtract = 1, ReverseSubtract = 2, Min = 3, Max = 4 });
byte_enum!(CompareFunc {
    Never = 0, Less = 1, Equal = 2, LessEqual = 3,
    Greater = 4, NotEqual = 5, GreaterEqual = 6, Always = 7,
});
byte_enum!(CullMode { None = 0, Front = 1, Back = 2 });
byte_enum!(FrontFace { CounterClockwise = 0, Clockwise = 1 });
byte_enum!(PolygonMode { Fill = 0, Line = 1, Point = 2 });
byte_enum!(Topology {
    TriangleList = 0, TriangleStrip = 1, LineList = 2,
    LineStrip = 3, PointList = 4,
});
byte_enum!(TextureFormat {
    Undefined = 0, R8Unorm = 1, Rg8Unorm = 2, Rgba8Unorm = 3,
    Rgba8Srgb = 4, Bgra8Unorm = 5, R16Float = 6, Rg16Float = 7,
    Rgba16Float = 8, R32Float = 9, Rgba32Float = 10,
    Depth16Unorm = 11, Depth24Plus = 12, Depth32Float = 13,
    Depth24PlusStencil8 = 14,
});
byte_enum!(VertexFormat {
    Float32 = 0, Float32x2 = 1, Float32x3 = 2, Float32x4 = 3,
    Uint32 = 4, Sint32 = 5, Unorm8x4 = 6, Snorm8x4 = 7,
});
byte_enum!(InputRate { Vertex = 0, Instance = 1 });

impl TextureFormat {
    pub fn is_depth(self) -> bool {
        matches!(
            self,
            TextureFormat::Depth16Unorm
                | TextureFormat::Depth24Plus
                | TextureFormat::Depth32Float
                | TextureFormat::Depth24PlusStencil8
        )
    }
}

/// Colour blending state for one render target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BlendState {
    pub enabled: bool,
    pub src_color: BlendFactor,
    pub dst_color: BlendFactor,
    pub color_op: BlendOp,
    pub src_alpha: BlendFactor,
    pub dst_alpha: BlendFactor,
    pub alpha_op: BlendOp,
    /// Bitmask of writable channels: R=1, G=2, B=4, A=8.
    pub write_mask: u8,
}

impl Default for BlendState {
    fn default() -> Self {
        Self {
            enabled: false,
            src_color: BlendFactor::One,
            dst_color: BlendFactor::Zero,
            color_op: BlendOp::Add,
            src_alpha: BlendFactor::One,
            dst_alpha: BlendFactor::Zero,
            alpha_op: BlendOp::Add,
            write_mask: 0x0f,
        }
    }
}

impl BlendState {
    /// Standard premultiplied-alpha blending.
    pub fn alpha_blend() -> Self {
        Self {
            enabled: true,
            src_color: BlendFactor::SrcAlpha,
            dst_color: BlendFactor::OneMinusSrcAlpha,
            src_alpha: BlendFactor::One,
            dst_alpha: BlendFactor::OneMinusSrcAlpha,
            ..Self::default()
        }
    }
}

/// Depth (and stencil-test switch) state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DepthState {
    pub test_enabled: bool,
    pub write_enabled: bool,
    pub compare: CompareFunc,
    pub stencil_enabled: bool,
    /// Depth bias in fixed units; hashed by bit pattern via `i32`.
    pub bias: i32,
    /// Slope-scaled bias, stored as raw `f32` bits for exact hashing.
    pub slope_bias_bits: u32,
}

impl Default for DepthState {
    fn default() -> Self {
        Self {
            test_enabled: true,
            write_enabled: true,
            compare: CompareFunc::Less,
            stencil_enabled: false,
            bias: 0,
            slope_bias_bits: 0.0f32.to_bits(),
        }
    }
}

/// Rasteriser state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RasterState {
    pub cull: CullMode,
    pub front_face: FrontFace,
    pub polygon_mode: PolygonMode,
    pub depth_clamp: bool,
}

impl Default for RasterState {
    fn default() -> Self {
        Self {
            cull: CullMode::Back,
            front_face: FrontFace::CounterClockwise,
            polygon_mode: PolygonMode::Fill,
            depth_clamp: false,
        }
    }
}

/// One vertex attribute in a buffer layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VertexAttribute {
    pub location: u32,
    pub format: VertexFormat,
    pub offset: u32,
}

/// Layout of one vertex buffer binding.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct VertexBufferLayout {
    pub stride: u32,
    pub input_rate: InputRate,
    pub attributes: Vec<VertexAttribute>,
}

/// Full pipeline state descriptor.
///
/// Shader ids are content hashes / registry ids owned by the shader
/// system; this crate only requires that the same shader bytecode always
/// carries the same id and different bytecode a different one. `0` is
/// reserved as "no shader" and is rejected for the vertex stage of a
/// graphics pipeline.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PsoDescriptor {
    pub vertex_shader: u64,
    pub fragment_shader: Option<u64>,
    pub geometry_shader: Option<u64>,
    pub compute_shader: Option<u64>,
    pub topology: Topology,
    pub blend: Vec<BlendState>,
    pub depth: DepthState,
    pub raster: RasterState,
    pub color_formats: Vec<TextureFormat>,
    pub depth_format: Option<TextureFormat>,
    pub vertex_layouts: Vec<VertexBufferLayout>,
    pub sample_count: u32,
    /// Human-readable label for debugging; deliberately *excluded* from
    /// the key — renaming a pipeline must not recompile it.
    pub label: String,
}

impl Default for PsoDescriptor {
    fn default() -> Self {
        Self {
            vertex_shader: 0,
            fragment_shader: None,
            geometry_shader: None,
            compute_shader: None,
            topology: Topology::TriangleList,
            blend: vec![BlendState::default()],
            depth: DepthState::default(),
            raster: RasterState::default(),
            color_formats: vec![TextureFormat::Rgba8Srgb],
            depth_format: Some(TextureFormat::Depth32Float),
            vertex_layouts: Vec::new(),
            sample_count: 1,
            label: String::new(),
        }
    }
}

impl PsoDescriptor {
    /// A minimal graphics pipeline: vertex + fragment, one sRGB target.
    pub fn graphics(vertex_shader: u64, fragment_shader: u64) -> Self {
        Self {
            vertex_shader,
            fragment_shader: Some(fragment_shader),
            ..Self::default()
        }
    }

    /// Check internal consistency. Called by the cache on insert and by
    /// manifest import; a descriptor that fails here is never cached.
    pub fn validate(&self) -> Result<()> {
        let bad = |m: &str| Err(PsoError::InvalidDescriptor(m.to_string()));
        if self.compute_shader.is_some() {
            if self.vertex_shader != 0 || self.fragment_shader.is_some() {
                return bad("compute pipeline must not carry graphics stages");
            }
        } else if self.vertex_shader == 0 {
            return bad("graphics pipeline needs a non-zero vertex shader id");
        }
        if self.blend.len() != self.color_formats.len() {
            return bad("blend state count must match colour target count");
        }
        if self.color_formats.iter().any(|f| f.is_depth() || *f == TextureFormat::Undefined) {
            return bad("colour target format is a depth/undefined format");
        }
        if let Some(df) = self.depth_format {
            if !df.is_depth() {
                return bad("depth format is not a depth format");
            }
        } else if self.depth.test_enabled || self.depth.write_enabled {
            return bad("depth test/write enabled without a depth format");
        }
        if !matches!(self.sample_count, 1 | 2 | 4 | 8 | 16) {
            return bad("sample_count must be 1, 2, 4, 8 or 16");
        }
        for layout in &self.vertex_layouts {
            if layout.stride == 0 && !layout.attributes.is_empty() {
                return bad("vertex layout with attributes needs a non-zero stride");
            }
            let mut locations: Vec<u32> = layout.attributes.iter().map(|a| a.location).collect();
            locations.sort_unstable();
            if locations.windows(2).any(|w| w[0] == w[1]) {
                return bad("duplicate vertex attribute location in one layout");
            }
        }
        Ok(())
    }

    /// Canonical byte encoding (label excluded). Deterministic across
    /// platforms: fixed field order, little-endian integers, explicit
    /// lengths for every sequence.
    pub fn canonical_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(128);
        let mut w = Writer(&mut out);
        w.u64(self.vertex_shader);
        w.opt_u64(self.fragment_shader);
        w.opt_u64(self.geometry_shader);
        w.opt_u64(self.compute_shader);
        w.u8(self.topology.to_byte());
        w.u32(self.blend.len() as u32);
        for b in &self.blend {
            w.bool(b.enabled);
            w.u8(b.src_color.to_byte());
            w.u8(b.dst_color.to_byte());
            w.u8(b.color_op.to_byte());
            w.u8(b.src_alpha.to_byte());
            w.u8(b.dst_alpha.to_byte());
            w.u8(b.alpha_op.to_byte());
            w.u8(b.write_mask);
        }
        w.bool(self.depth.test_enabled);
        w.bool(self.depth.write_enabled);
        w.u8(self.depth.compare.to_byte());
        w.bool(self.depth.stencil_enabled);
        w.i32(self.depth.bias);
        w.u32(self.depth.slope_bias_bits);
        w.u8(self.raster.cull.to_byte());
        w.u8(self.raster.front_face.to_byte());
        w.u8(self.raster.polygon_mode.to_byte());
        w.bool(self.raster.depth_clamp);
        w.u32(self.color_formats.len() as u32);
        for f in &self.color_formats {
            w.u8(f.to_byte());
        }
        w.u8(match self.depth_format {
            Some(f) => f.to_byte(),
            None => 0xff,
        });
        w.u32(self.vertex_layouts.len() as u32);
        for layout in &self.vertex_layouts {
            w.u32(layout.stride);
            w.u8(layout.input_rate.to_byte());
            w.u32(layout.attributes.len() as u32);
            for a in &layout.attributes {
                w.u32(a.location);
                w.u8(a.format.to_byte());
                w.u32(a.offset);
            }
        }
        w.u32(self.sample_count);
        out
    }

    /// Inverse of [`Self::canonical_bytes`]. The label comes back empty.
    pub fn from_canonical_bytes(bytes: &[u8]) -> Result<Self> {
        let mut r = Reader { bytes, pos: 0 };
        let vertex_shader = r.u64()?;
        let fragment_shader = r.opt_u64()?;
        let geometry_shader = r.opt_u64()?;
        let compute_shader = r.opt_u64()?;
        let topology = Topology::from_byte(r.u8()?)?;
        let blend_len = r.len(64, "blend")?;
        let mut blend = Vec::with_capacity(blend_len);
        for _ in 0..blend_len {
            blend.push(BlendState {
                enabled: r.bool()?,
                src_color: BlendFactor::from_byte(r.u8()?)?,
                dst_color: BlendFactor::from_byte(r.u8()?)?,
                color_op: BlendOp::from_byte(r.u8()?)?,
                src_alpha: BlendFactor::from_byte(r.u8()?)?,
                dst_alpha: BlendFactor::from_byte(r.u8()?)?,
                alpha_op: BlendOp::from_byte(r.u8()?)?,
                write_mask: r.u8()?,
            });
        }
        let depth = DepthState {
            test_enabled: r.bool()?,
            write_enabled: r.bool()?,
            compare: CompareFunc::from_byte(r.u8()?)?,
            stencil_enabled: r.bool()?,
            bias: r.i32()?,
            slope_bias_bits: r.u32()?,
        };
        let raster = RasterState {
            cull: CullMode::from_byte(r.u8()?)?,
            front_face: FrontFace::from_byte(r.u8()?)?,
            polygon_mode: PolygonMode::from_byte(r.u8()?)?,
            depth_clamp: r.bool()?,
        };
        let fmt_len = r.len(64, "color_formats")?;
        let mut color_formats = Vec::with_capacity(fmt_len);
        for _ in 0..fmt_len {
            color_formats.push(TextureFormat::from_byte(r.u8()?)?);
        }
        let depth_format = match r.u8()? {
            0xff => None,
            b => Some(TextureFormat::from_byte(b)?),
        };
        let layout_len = r.len(64, "vertex_layouts")?;
        let mut vertex_layouts = Vec::with_capacity(layout_len);
        for _ in 0..layout_len {
            let stride = r.u32()?;
            let input_rate = InputRate::from_byte(r.u8()?)?;
            let attr_len = r.len(64, "attributes")?;
            let mut attributes = Vec::with_capacity(attr_len);
            for _ in 0..attr_len {
                attributes.push(VertexAttribute {
                    location: r.u32()?,
                    format: VertexFormat::from_byte(r.u8()?)?,
                    offset: r.u32()?,
                });
            }
            vertex_layouts.push(VertexBufferLayout { stride, input_rate, attributes });
        }
        let sample_count = r.u32()?;
        if r.pos != bytes.len() {
            return Err(PsoError::CorruptDescriptor("trailing bytes".into()));
        }
        let desc = Self {
            vertex_shader,
            fragment_shader,
            geometry_shader,
            compute_shader,
            topology,
            blend,
            depth,
            raster,
            color_formats,
            depth_format,
            vertex_layouts,
            sample_count,
            label: String::new(),
        };
        desc.validate()
            .map_err(|e| PsoError::CorruptDescriptor(e.to_string()))?;
        Ok(desc)
    }

    /// Stable key: hash of the canonical encoding.
    pub fn key(&self) -> PsoKey {
        PsoKey(fnv1a_64(&self.canonical_bytes()))
    }

    /// Rough compile-cost estimate in milliseconds, for pre-warm
    /// budgeting when the caller has no measured figure. Heuristic only:
    /// base cost per stage plus a term for target/attribute complexity.
    /// Replace with measured driver timings where available.
    pub fn estimated_compile_ms(&self) -> f32 {
        let stages = 1
            + self.fragment_shader.is_some() as u32
            + self.geometry_shader.is_some() as u32
            + self.compute_shader.is_some() as u32;
        let attrs: usize = self.vertex_layouts.iter().map(|l| l.attributes.len()).sum();
        0.8 * stages as f32
            + 0.15 * self.color_formats.len() as f32
            + 0.05 * attrs as f32
            + if self.sample_count > 1 { 0.3 } else { 0.0 }
    }
}

struct Writer<'a>(&'a mut Vec<u8>);
impl Writer<'_> {
    fn u8(&mut self, v: u8) { self.0.push(v); }
    fn bool(&mut self, v: bool) { self.u8(v as u8); }
    fn u32(&mut self, v: u32) { self.0.extend_from_slice(&v.to_le_bytes()); }
    fn i32(&mut self, v: i32) { self.0.extend_from_slice(&v.to_le_bytes()); }
    fn u64(&mut self, v: u64) { self.0.extend_from_slice(&v.to_le_bytes()); }
    fn opt_u64(&mut self, v: Option<u64>) {
        match v {
            Some(x) => { self.u8(1); self.u64(x); }
            None => self.u8(0),
        }
    }
}

struct Reader<'a> { bytes: &'a [u8], pos: usize }
impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8]> {
        let end = self.pos.checked_add(n).ok_or(PsoError::Truncated)?;
        let slice = self.bytes.get(self.pos..end).ok_or(PsoError::Truncated)?;
        self.pos = end;
        Ok(slice)
    }
    fn u8(&mut self) -> Result<u8> { Ok(self.take(1)?[0]) }
    fn bool(&mut self) -> Result<bool> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            other => Err(PsoError::CorruptDescriptor(format!("bool byte {other}"))),
        }
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn opt_u64(&mut self) -> Result<Option<u64>> {
        match self.u8()? {
            0 => Ok(None),
            1 => Ok(Some(self.u64()?)),
            other => Err(PsoError::CorruptDescriptor(format!("option tag {other}"))),
        }
    }
    /// Read a sequence length, rejecting implausible counts up front so a
    /// corrupt manifest cannot force a huge allocation.
    fn len(&mut self, max: u32, what: &str) -> Result<usize> {
        let n = self.u32()?;
        if n > max {
            return Err(PsoError::CorruptDescriptor(format!("{what} length {n} > {max}")));
        }
        Ok(n as usize)
    }
}
