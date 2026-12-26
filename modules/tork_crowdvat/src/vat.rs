//! Vertex animation texture (VAT) sampling math.
//!
//! Layout convention: texture columns are vertices, rows are
//! animation frames. A texel stores a vertex position normalised
//! into the clip's bounds; playback samples two adjacent frames
//! and blends. This module is the CPU-side math (frame selection,
//! UVs, decode); baking and shading live elsewhere.

#[derive(Clone, Copy, Debug)]
pub struct VatClip {
    pub frame_count: u32,
    pub fps: f32,
    pub looping: bool,
    /// Position bounds the texture values were normalised into.
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    /// Texture width = vertex count (columns are vertices).
    pub texture_width: u32,
    /// Texture height = frame count (rows are frames).
    pub texture_height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VatSample {
    pub frame_a: u32,
    pub frame_b: u32,
    /// Blend factor from frame_a to frame_b, 0..1.
    pub blend: f32,
}

impl VatClip {
    pub fn duration_s(&self) -> f32 {
        if self.fps > 0.0 {
            self.frame_count as f32 / self.fps
        } else {
            0.0
        }
    }

    /// Frame pair + blend for a playback time. Looping clips wrap;
    /// non-looping clips clamp on the last frame.
    pub fn sample(&self, time_s: f32) -> VatSample {
        if self.frame_count == 0 {
            return VatSample { frame_a: 0, frame_b: 0, blend: 0.0 };
        }
        let pos = (time_s.max(0.0) * self.fps).max(0.0);
        if self.looping {
            let wrapped = pos % self.frame_count as f32;
            let a = wrapped.floor() as u32 % self.frame_count;
            let b = (a + 1) % self.frame_count;
            VatSample {
                frame_a: a,
                frame_b: b,
                blend: wrapped - wrapped.floor(),
            }
        } else if pos >= (self.frame_count - 1) as f32 {
            let last = self.frame_count - 1;
            VatSample { frame_a: last, frame_b: last, blend: 0.0 }
        } else {
            let a = pos.floor() as u32;
            VatSample {
                frame_a: a,
                frame_b: a + 1,
                blend: pos - pos.floor(),
            }
        }
    }

    /// Texel-centre UV for one vertex in one frame.
    pub fn uv(&self, vertex_index: u32, frame: u32) -> [f32; 2] {
        [
            (vertex_index as f32 + 0.5) / self.texture_width.max(1) as f32,
            (frame as f32 + 0.5) / self.texture_height.max(1) as f32,
        ]
    }

    /// Decode a normalised texture value (0..1 per channel) back
    /// into a position using the clip bounds.
    pub fn decode_position(&self, rgb: [f32; 3]) -> [f32; 3] {
        let mut out = [0.0; 3];
        for i in 0..3 {
            out[i] = self.bounds_min[i]
                + (self.bounds_max[i] - self.bounds_min[i]) * rgb[i].clamp(0.0, 1.0);
        }
        out
    }
}

/// Blend two decoded vertex positions by a sample's blend factor.
pub fn interpolate(a: [f32; 3], b: [f32; 3], blend: f32) -> [f32; 3] {
    let t = blend.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}
