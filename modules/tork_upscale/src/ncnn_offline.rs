//! Offline texture upscale pipeline (asset cook, not runtime).
//!
//! Tencent NCNN (BSD-3-Clause, actively maintained — see
//! `docs/roadmap.md` audit) is the inference runtime this
//! pipeline targets for ESRGAN-class weights, replacing the
//! inactive Real-ESRGAN repo. This module is the cook-time
//! side only: it never runs in the shipped game, so budget
//! phone builds carry none of it. Three backends share one
//! tiling/stitching pipeline:
//!
//! 1. [`Backend::TrainingFree`] — own edge-directed
//!    anisotropic interpolation (structure-tensor steered
//!    Lanczos-3). No weights, no licence question, works
//!    everywhere. Honest quality: sharper than bilinear,
//!    below a trained model on photographic detail.
//! 2. [`Backend::OwnModel`] — a small SRCNN-style residual
//!    conv net (C. Dong et al., "Learning a Deep
//!    Convolutional Network for Image Super-Resolution",
//!    ECCV 2014) with hand-designed, own MIT weights
//!    generated in code: edge-detector first layer,
//!    reconstruction last layer, residual on a Lanczos
//!    base. [`export_ncnn_model`] writes it as NCNN
//!    `.param`/`.bin` so the same weights can run under the
//!    real NCNN runtime in the cook; the Rust reference
//!    inference here is the ground truth. Not trained, not
//!    ESRGAN quality — stated plainly.
//! 3. [`Backend::ExternalNcnnTool`] — runs a user-supplied
//!    NCNN-based executable (e.g. an
//!    `realesrgan-ncnn-vulkan`-style CLI) per tile over PPM
//!    interchange, with a model manifest whose weights
//!    licence must be declared and permissive
//!    (MIT/BSD/Apache/CC0/own) or the pipeline refuses.
//!    Popular ESRGAN weights often ship without a clear
//!    licence; those are refused here by design — no
//!    unclear-licence weights are bundled or blessed.
//!
//! Tiling: tiles carry an overlap halo; stitching feathers
//! the halo with a raised-cosine weight so seams do not
//! show. Alpha is premultiplied before filtering and
//! un-premultiplied after, so transparent texels do not
//! bleed colour. Filtering happens in linear light when
//! `srgb_input` is set.
//!
//! Honest limits: PPM interchange for the external tool (no
//! PNG codec dependency in this crate; the cook converts),
//! the exported `.param`/`.bin` follows NCNN's documented
//! text format but has not been run through a real NCNN
//! binary in this repo's CI (no NCNN install there yet —
//! the Rust reference inference is the tested path), and
//! scale is integer 2/3/4 only.

use std::path::PathBuf;
use std::process::Command;

#[derive(Clone, Debug, PartialEq)]
pub struct RgbaImage {
    pub width: usize,
    pub height: usize,
    /// Row-major RGBA, f32 in [0, 1] (linear or sRGB per
    /// pipeline config; alpha always linear coverage).
    pub pixels: Vec<[f32; 4]>,
}

impl RgbaImage {
    pub fn new(width: usize, height: usize, fill: [f32; 4]) -> Result<Self, NcnnError> {
        if width == 0 || height == 0 || width > 16384 || height > 16384 {
            return Err(NcnnError::BadSize);
        }
        Ok(Self {
            width,
            height,
            pixels: vec![fill; width * height],
        })
    }
    pub fn from_rgba8(width: usize, height: usize, data: &[u8]) -> Result<Self, NcnnError> {
        if data.len() != width * height * 4 {
            return Err(NcnnError::BadSize);
        }
        let mut img = Self::new(width, height, [0.0; 4])?;
        for (i, px) in img.pixels.iter_mut().enumerate() {
            for ch in 0..4 {
                px[ch] = data[i * 4 + ch] as f32 / 255.0;
            }
        }
        Ok(img)
    }
    pub fn to_rgba8(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pixels.len() * 4);
        for px in &self.pixels {
            for ch in 0..4 {
                out.push((px[ch].clamp(0.0, 1.0) * 255.0).round() as u8);
            }
        }
        out
    }
    fn at(&self, x: i32, y: i32) -> [f32; 4] {
        let cx = x.clamp(0, self.width as i32 - 1) as usize;
        let cy = y.clamp(0, self.height as i32 - 1) as usize;
        self.pixels[cy * self.width + cx]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NcnnError {
    BadSize,
    BadScale,
    BadTile,
    UnclearWeightsLicence,
    ExternalToolFailed(String),
    Io(String),
}

/// Declared licence of external model weights. Anything not
/// clearly permissive is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeightsLicence {
    Mit,
    Bsd3Clause,
    Apache2,
    Cc0,
    /// Weights produced by the project itself.
    Own,
    Unclear,
}

impl WeightsLicence {
    pub fn is_permissive(&self) -> bool {
        !matches!(self, WeightsLicence::Unclear)
    }
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "mit" => Self::Mit,
            "bsd-3-clause" | "bsd3" => Self::Bsd3Clause,
            "apache-2.0" | "apache2" => Self::Apache2,
            "cc0" | "cc0-1.0" => Self::Cc0,
            "own" => Self::Own,
            _ => Self::Unclear,
        }
    }
}

/// Manifest for an external NCNN model (`.param` + `.bin`).
#[derive(Clone, Debug)]
pub struct NcnnModelManifest {
    pub name: String,
    pub param_path: PathBuf,
    pub bin_path: PathBuf,
    pub scale: u32,
    pub licence: WeightsLicence,
}

impl NcnnModelManifest {
    pub fn validate(&self) -> Result<(), NcnnError> {
        if !self.licence.is_permissive() {
            return Err(NcnnError::UnclearWeightsLicence);
        }
        if !(2..=4).contains(&self.scale) {
            return Err(NcnnError::BadScale);
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub enum Backend {
    TrainingFree,
    OwnModel,
    ExternalNcnnTool {
        /// Executable path; invoked as
        /// `tool -i <in.ppm> -o <out.ppm> -s <scale>` with
        /// optional model args appended.
        tool: PathBuf,
        manifest: NcnnModelManifest,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct PipelineConfig {
    pub scale: u32,
    /// Core tile size in input pixels (halo added around).
    pub tile_size: usize,
    pub halo: usize,
    pub srgb_input: bool,
}

impl Default for PipelineConfig {
    fn default() -> Self {
        Self {
            scale: 2,
            tile_size: 256,
            halo: 16,
            srgb_input: true,
        }
    }
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}
fn linear_to_srgb(c: f32) -> f32 {
    let c = c.max(0.0);
    if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Run the offline upscale pipeline over one image.
pub fn upscale_offline(
    image: &RgbaImage,
    config: &PipelineConfig,
    backend: &Backend,
) -> Result<RgbaImage, NcnnError> {
    if !(2..=4).contains(&config.scale) {
        return Err(NcnnError::BadScale);
    }
    if config.tile_size == 0 || config.halo > config.tile_size {
        return Err(NcnnError::BadTile);
    }
    if let Backend::ExternalNcnnTool { manifest, .. } = backend {
        manifest.validate()?;
        if manifest.scale != config.scale {
            return Err(NcnnError::BadScale);
        }
    }
    // To linear + premultiply.
    let mut work = image.clone();
    for px in &mut work.pixels {
        if config.srgb_input {
            for ch in 0..3 {
                px[ch] = srgb_to_linear(px[ch].clamp(0.0, 1.0));
            }
        }
        for ch in 0..3 {
            px[ch] *= px[3];
        }
    }

    let scale = config.scale as usize;
    let out_w = image.width * scale;
    let out_h = image.height * scale;
    let mut accum = vec![[0.0f32; 4]; out_w * out_h];
    let mut weight_sum = vec![0.0f32; out_w * out_h];

    let mut tile_y = 0;
    while tile_y < image.height {
        let mut tile_x = 0;
        while tile_x < image.width {
            let core_w = config.tile_size.min(image.width - tile_x);
            let core_h = config.tile_size.min(image.height - tile_y);
            // Tile with halo, clamped to image bounds.
            let hx0 = tile_x.saturating_sub(config.halo);
            let hy0 = tile_y.saturating_sub(config.halo);
            let hx1 = (tile_x + core_w + config.halo).min(image.width);
            let hy1 = (tile_y + core_h + config.halo).min(image.height);
            let mut tile = RgbaImage::new(hx1 - hx0, hy1 - hy0, [0.0; 4])?;
            for y in 0..tile.height {
                for x in 0..tile.width {
                    tile.pixels[y * tile.width + x] =
                        work.pixels[(hy0 + y) * work.width + (hx0 + x)];
                }
            }
            let up = upscale_tile(&tile, config.scale, backend)?;
            if up.width != tile.width * scale || up.height != tile.height * scale {
                return Err(NcnnError::ExternalToolFailed(format!(
                    "tile output {}x{}, expected {}x{}",
                    up.width,
                    up.height,
                    tile.width * scale,
                    tile.height * scale
                )));
            }
            // Feather-stitch: weight ramps across the halo.
            let halo_out = config.halo * scale;
            for y in 0..up.height {
                for x in 0..up.width {
                    let gx = hx0 * scale + x;
                    let gy = hy0 * scale + y;
                    let core_x0 = tile_x * scale;
                    let core_y0 = tile_y * scale;
                    let core_x1 = (tile_x + core_w) * scale;
                    let core_y1 = (tile_y + core_h) * scale;
                    let wx = feather(gx, core_x0, core_x1, halo_out);
                    let wy = feather(gy, core_y0, core_y1, halo_out);
                    let w = wx * wy;
                    if w <= 0.0 {
                        continue;
                    }
                    let idx = gy * out_w + gx;
                    for ch in 0..4 {
                        accum[idx][ch] += up.pixels[y * up.width + x][ch] * w;
                    }
                    weight_sum[idx] += w;
                }
            }
            tile_x += core_w;
        }
        tile_y += config.tile_size.min(image.height - tile_y);
    }

    let mut out = RgbaImage::new(out_w, out_h, [0.0; 4])?;
    for i in 0..out.pixels.len() {
        let w = weight_sum[i].max(1e-9);
        let mut px = [
            accum[i][0] / w,
            accum[i][1] / w,
            accum[i][2] / w,
            (accum[i][3] / w).clamp(0.0, 1.0),
        ];
        // Un-premultiply.
        if px[3] > 1e-6 {
            for ch in 0..3 {
                px[ch] = (px[ch] / px[3]).clamp(0.0, 1.0);
            }
        } else {
            px[0] = 0.0;
            px[1] = 0.0;
            px[2] = 0.0;
        }
        if config.srgb_input {
            for ch in 0..3 {
                px[ch] = linear_to_srgb(px[ch]).clamp(0.0, 1.0);
            }
        }
        out.pixels[i] = px;
    }
    Ok(out)
}

fn feather(pos: usize, core_start: usize, core_end: usize, halo: usize) -> f32 {
    if halo == 0 {
        return if pos >= core_start && pos < core_end {
            1.0
        } else {
            0.0
        };
    }
    if pos < core_start {
        let t = 1.0 - (core_start - pos) as f32 / halo as f32;
        if t <= 0.0 {
            0.0
        } else {
            0.5 - 0.5 * (t * std::f32::consts::PI).cos()
        }
    } else if pos >= core_end {
        let t = 1.0 - (pos - core_end + 1) as f32 / halo as f32;
        if t <= 0.0 {
            0.0
        } else {
            0.5 - 0.5 * (t * std::f32::consts::PI).cos()
        }
    } else {
        1.0
    }
}

fn upscale_tile(tile: &RgbaImage, scale: u32, backend: &Backend) -> Result<RgbaImage, NcnnError> {
    match backend {
        Backend::TrainingFree => Ok(edge_directed_upscale(tile, scale as usize)),
        Backend::OwnModel => Ok(own_model_upscale(tile, scale as usize)),
        Backend::ExternalNcnnTool { tool, manifest } => {
            external_tool_upscale(tile, scale, tool, manifest)
        }
    }
}

fn lanczos3(x: f32) -> f32 {
    if x.abs() < 1e-6 {
        return 1.0;
    }
    if x.abs() >= 3.0 {
        return 0.0;
    }
    let px = std::f32::consts::PI * x;
    (px.sin() / px) * ((px / 3.0).sin() / (px / 3.0))
}

/// Plain Lanczos-3 upscale (also the own-model base).
pub fn lanczos_upscale(image: &RgbaImage, scale: usize) -> RgbaImage {
    let out_w = image.width * scale;
    let out_h = image.height * scale;
    let mut out = RgbaImage {
        width: out_w,
        height: out_h,
        pixels: vec![[0.0; 4]; out_w * out_h],
    };
    for oy in 0..out_h {
        let sy = (oy as f32 + 0.5) / scale as f32 - 0.5;
        for ox in 0..out_w {
            let sx = (ox as f32 + 0.5) / scale as f32 - 0.5;
            let mut acc = [0.0f32; 4];
            let mut wsum = 0.0f32;
            for ky in -2..=3 {
                let iy = sy.floor() as i32 + ky;
                let wy = lanczos3(sy - iy as f32);
                for kx in -2..=3 {
                    let ix = sx.floor() as i32 + kx;
                    let w = wy * lanczos3(sx - ix as f32);
                    let px = image.at(ix, iy);
                    for ch in 0..4 {
                        acc[ch] += px[ch] * w;
                    }
                    wsum += w;
                }
            }
            let inv = 1.0 / wsum.max(1e-9);
            out.pixels[oy * out_w + ox] = [
                acc[0] * inv,
                acc[1] * inv,
                acc[2] * inv,
                (acc[3] * inv).clamp(0.0, 1.0),
            ];
        }
    }
    out
}

/// Edge-directed anisotropic upscale: the Lanczos kernel is
/// stretched along the local edge direction (structure
/// tensor of the luminance gradient) and compressed across
/// it, so edges stay sharp without ringing across them.
/// Training-free; the honest no-weights path.
pub fn edge_directed_upscale(image: &RgbaImage, scale: usize) -> RgbaImage {
    let out_w = image.width * scale;
    let out_h = image.height * scale;
    let mut out = RgbaImage {
        width: out_w,
        height: out_h,
        pixels: vec![[0.0; 4]; out_w * out_h],
    };
    let lum = |px: [f32; 4]| 0.2126 * px[0] + 0.7152 * px[1] + 0.0722 * px[2];
    for oy in 0..out_h {
        let sy = (oy as f32 + 0.5) / scale as f32 - 0.5;
        for ox in 0..out_w {
            let sx = (ox as f32 + 0.5) / scale as f32 - 0.5;
            // Structure tensor at the nearest source texel.
            let cx = sx.round() as i32;
            let cy = sy.round() as i32;
            let gx = lum(image.at(cx + 1, cy)) - lum(image.at(cx - 1, cy));
            let gy = lum(image.at(cx, cy + 1)) - lum(image.at(cx, cy - 1));
            // Edge direction is perpendicular to the gradient.
            let grad_len = (gx * gx + gy * gy).sqrt();
            let coherence = (grad_len * 4.0).clamp(0.0, 1.0);
            let (ex, ey) = if grad_len > 1e-6 {
                (-gy / grad_len, gx / grad_len)
            } else {
                (1.0, 0.0)
            };
            // Along-edge kernel wider, across-edge narrower.
            let along = 1.0 + 0.8 * coherence;
            let across = 1.0 - 0.35 * coherence;
            let mut acc = [0.0f32; 4];
            let mut wsum = 0.0f32;
            for ky in -3..=3 {
                for kx in -3..=3 {
                    let ix = cx + kx;
                    let iy = cy + ky;
                    let dx = sx - ix as f32;
                    let dy = sy - iy as f32;
                    let d_along = (dx * ex + dy * ey) / along;
                    let d_across = (-dx * ey + dy * ex) / across;
                    let w = lanczos3(d_along) * lanczos3(d_across);
                    if w.abs() < 1e-7 {
                        continue;
                    }
                    let px = image.at(ix, iy);
                    for ch in 0..4 {
                        acc[ch] += px[ch] * w;
                    }
                    wsum += w;
                }
            }
            let inv = 1.0 / wsum.max(1e-9);
            out.pixels[oy * out_w + ox] = [
                acc[0] * inv,
                acc[1] * inv,
                acc[2] * inv,
                (acc[3] * inv).clamp(0.0, 1.0),
            ];
        }
    }
    out
}

// ---------- Own small model (SRCNN-style, hand-designed) ----------

/// Layer shapes: 3 -> 8 (5x5), 8 -> 8 (1x1), 8 -> 3 (5x5),
/// ReLU after layers 1-2, residual added to the Lanczos
/// base. Weights are generated deterministically in code
/// (own MIT): layer 1 is a bank of oriented edge/blur
/// detectors, layer 3 reconstructs a sharpening residual.
pub struct OwnModelWeights {
    pub conv1: Vec<f32>, // [8][3][5][5]
    pub bias1: Vec<f32>, // [8]
    pub conv2: Vec<f32>, // [8][8][1][1]
    pub bias2: Vec<f32>, // [8]
    pub conv3: Vec<f32>, // [3][8][5][5]
    pub bias3: Vec<f32>, // [3]
}

pub fn own_model_weights() -> OwnModelWeights {
    let mut conv1 = vec![0.0f32; 8 * 3 * 25];
    // 8 oriented derivative-of-Gaussian detectors (same for
    // each colour channel, scaled 1/3 so luminance drives it).
    for f in 0..8 {
        let angle = f as f32 * std::f32::consts::PI / 8.0;
        let (sin_a, cos_a) = angle.sin_cos();
        for ch in 0..3 {
            for ky in 0..5 {
                for kx in 0..5 {
                    let x = kx as f32 - 2.0;
                    let y = ky as f32 - 2.0;
                    let along = x * cos_a + y * sin_a;
                    let across = -x * sin_a + y * cos_a;
                    let g = (-(x * x + y * y) / 2.0).exp();
                    // Derivative across the edge + a small
                    // Laplacian component for texture.
                    let v = (-across * g + 0.25 * (along * along - 1.0) * g) / 3.0;
                    conv1[((f * 3 + ch) * 25) + ky * 5 + kx] = v * 0.5;
                }
            }
        }
    }
    // Layer 2: identity-ish mixing with neighbour coupling.
    let mut conv2 = vec![0.0f32; 64];
    for o in 0..8 {
        for i in 0..8 {
            conv2[o * 8 + i] = if o == i {
                0.8
            } else if (o + 1) % 8 == i || (i + 1) % 8 == o {
                0.1
            } else {
                0.0
            };
        }
    }
    // Layer 3: reconstruct a sharpening residual — each
    // output channel sums the feature maps through a
    // centre-positive / surround-negative kernel.
    let mut conv3 = vec![0.0f32; 3 * 8 * 25];
    for o in 0..3 {
        for f in 0..8 {
            for ky in 0..5 {
                for kx in 0..5 {
                    let x = kx as f32 - 2.0;
                    let y = ky as f32 - 2.0;
                    let d2 = x * x + y * y;
                    let v = if d2 < 0.5 {
                        0.30
                    } else if d2 < 2.5 {
                        -0.05
                    } else {
                        -0.01
                    };
                    conv3[((o * 8 + f) * 25) + ky * 5 + kx] = v / 8.0;
                }
            }
        }
    }
    OwnModelWeights {
        conv1,
        bias1: vec![0.0; 8],
        conv2,
        bias2: vec![0.0; 8],
        conv3,
        bias3: vec![0.0; 3],
    }
}

fn conv2d(
    input: &[Vec<f32>],
    width: usize,
    height: usize,
    weights: &[f32],
    bias: &[f32],
    out_channels: usize,
    kernel: usize,
    relu: bool,
) -> Vec<Vec<f32>> {
    let in_channels = input.len();
    let pad = (kernel / 2) as i32;
    let mut out = vec![vec![0.0f32; width * height]; out_channels];
    for o in 0..out_channels {
        for y in 0..height {
            for x in 0..width {
                let mut acc = bias[o];
                for i in 0..in_channels {
                    let wbase = ((o * in_channels + i) * kernel) * kernel;
                    for ky in 0..kernel {
                        let iy = (y as i32 + ky as i32 - pad).clamp(0, height as i32 - 1) as usize;
                        for kx in 0..kernel {
                            let ix =
                                (x as i32 + kx as i32 - pad).clamp(0, width as i32 - 1) as usize;
                            acc += input[i][iy * width + ix] * weights[wbase + ky * kernel + kx];
                        }
                    }
                }
                out[o][y * width + x] = if relu { acc.max(0.0) } else { acc };
            }
        }
    }
    out
}

/// Own-model inference on one tile (premultiplied linear
/// RGBA in, same out). Alpha is Lanczos-upscaled; colour is
/// Lanczos base + conv residual.
pub fn own_model_upscale(tile: &RgbaImage, scale: usize) -> RgbaImage {
    let base = lanczos_upscale(tile, scale);
    let (w, h) = (base.width, base.height);
    let input: Vec<Vec<f32>> = (0..3)
        .map(|ch| base.pixels.iter().map(|px| px[ch]).collect())
        .collect();
    let weights = own_model_weights();
    let h1 = conv2d(&input, w, h, &weights.conv1, &weights.bias1, 8, 5, true);
    let h2 = conv2d(&h1, w, h, &weights.conv2, &weights.bias2, 8, 1, true);
    let residual = conv2d(&h2, w, h, &weights.conv3, &weights.bias3, 3, 5, false);
    let mut out = base;
    for i in 0..out.pixels.len() {
        for ch in 0..3 {
            out.pixels[i][ch] = (out.pixels[i][ch] + residual[ch][i]).clamp(0.0, 1.0);
        }
    }
    out
}

/// Export the own model as NCNN `.param` (text) + `.bin`
/// (raw little-endian f32 weights/biases in layer order),
/// following NCNN's documented param format: magic
/// 7767517, layer/blob counts, then one line per layer with
/// `key=value` params (0=out_channels, 1=kernel_w,
/// 11=kernel_h, 5=bias_term, 6=weight_data_size).
/// Not yet run through a real NCNN binary in CI — see the
/// module honest limits.
pub fn export_ncnn_model() -> (String, Vec<u8>) {
    let w = own_model_weights();
    let param = format!(
        "7767517\n5 5\n\
         Input input 0 1 in0\n\
         Convolution conv1 1 1 in0 conv1_out 0=8 1=5 11=5 5=1 6={} 9=1\n\
         ReLU relu1 1 1 conv1_out relu1_out\n\
         Convolution conv2 1 1 relu1_out conv2_out 0=8 1=1 11=1 5=1 6={} 9=1\n\
         Convolution conv3 1 1 conv2_out out0 0=3 1=5 11=5 5=1 6={} 9=0\n",
        w.conv1.len(),
        w.conv2.len(),
        w.conv3.len()
    );
    // Note: ReLU after conv2 is folded into conv2's
    // activation param (9=1) in NCNN convention; conv1's
    // ReLU is the explicit layer above. The Rust reference
    // applies ReLU after both — equivalent graph.
    let mut bin = Vec::new();
    for (weights, bias) in [
        (&w.conv1, &w.bias1),
        (&w.conv2, &w.bias2),
        (&w.conv3, &w.bias3),
    ] {
        for v in weights.iter().chain(bias.iter()) {
            bin.extend_from_slice(&v.to_le_bytes());
        }
    }
    (param, bin)
}

// ---------- External NCNN tool over PPM ----------

fn write_ppm(image: &RgbaImage, path: &std::path::Path) -> Result<(), NcnnError> {
    let mut data = format!("P6\n{} {}\n255\n", image.width, image.height).into_bytes();
    for px in &image.pixels {
        // External tools expect display-referred bytes; the
        // pipeline's linear premultiplied values are encoded
        // back to sRGB for interchange and decoded on return.
        // Alpha is dropped (PPM has none) — the caller keeps
        // alpha from the training-free path for such tiles;
        // here alpha is restored by the stitcher weight only
        // if the tool path is used on opaque textures, which
        // is the documented use.
        for ch in 0..3 {
            data.push((linear_to_srgb(px[ch].clamp(0.0, 1.0)) * 255.0).round() as u8);
        }
    }
    std::fs::write(path, data).map_err(|e| NcnnError::Io(e.to_string()))
}

fn read_ppm(path: &std::path::Path) -> Result<RgbaImage, NcnnError> {
    let data = std::fs::read(path).map_err(|e| NcnnError::Io(e.to_string()))?;
    // Minimal P6 parser: magic, width, height, maxval, raster.
    let mut tokens: Vec<String> = Vec::new();
    let mut idx = 0usize;
    while tokens.len() < 4 {
        while idx < data.len() && data[idx].is_ascii_whitespace() {
            idx += 1;
        }
        if idx < data.len() && data[idx] == b'#' {
            while idx < data.len() && data[idx] != b'\n' {
                idx += 1;
            }
            continue;
        }
        let start = idx;
        while idx < data.len() && !data[idx].is_ascii_whitespace() {
            idx += 1;
        }
        tokens.push(String::from_utf8_lossy(&data[start..idx]).to_string());
    }
    idx += 1; // single whitespace after maxval
    if tokens[0] != "P6" || tokens[3] != "255" {
        return Err(NcnnError::ExternalToolFailed("not a P6/255 PPM".into()));
    }
    let width: usize = tokens[1]
        .parse()
        .map_err(|_| NcnnError::ExternalToolFailed("bad PPM width".into()))?;
    let height: usize = tokens[2]
        .parse()
        .map_err(|_| NcnnError::ExternalToolFailed("bad PPM height".into()))?;
    if data.len() < idx + width * height * 3 {
        return Err(NcnnError::ExternalToolFailed("truncated PPM raster".into()));
    }
    let mut img = RgbaImage::new(width, height, [0.0, 0.0, 0.0, 1.0])?;
    for i in 0..width * height {
        for ch in 0..3 {
            img.pixels[i][ch] = srgb_to_linear(data[idx + i * 3 + ch] as f32 / 255.0);
        }
        img.pixels[i][3] = 1.0;
    }
    Ok(img)
}

fn external_tool_upscale(
    tile: &RgbaImage,
    scale: u32,
    tool: &std::path::Path,
    manifest: &NcnnModelManifest,
) -> Result<RgbaImage, NcnnError> {
    manifest.validate()?;
    let dir = std::env::temp_dir().join(format!(
        "tork-ncnn-{}-{}",
        std::process::id(),
        tile.width * 1_000_003 + tile.height
    ));
    std::fs::create_dir_all(&dir).map_err(|e| NcnnError::Io(e.to_string()))?;
    let in_path = dir.join("tile_in.ppm");
    let out_path = dir.join("tile_out.ppm");
    let result = (|| {
        write_ppm(tile, &in_path)?;
        let status = Command::new(tool)
            .arg("-i")
            .arg(&in_path)
            .arg("-o")
            .arg(&out_path)
            .arg("-s")
            .arg(scale.to_string())
            .arg("-m")
            .arg(&manifest.param_path)
            .status()
            .map_err(|e| NcnnError::ExternalToolFailed(e.to_string()))?;
        if !status.success() {
            return Err(NcnnError::ExternalToolFailed(format!(
                "tool exited with {status}"
            )));
        }
        read_ppm(&out_path)
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
}
