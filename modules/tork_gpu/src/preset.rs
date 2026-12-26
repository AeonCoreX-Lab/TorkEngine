//! The standard Tork frame graph preset: pass descriptors mirroring
//! the existing engine modules, wired in frame order.
//!
//! | Pass | Mirrors | Work |
//! |---|---|---|
//! | `ocean_spectrum` + `ocean_ifft` | `tork_ocean` | Tessendorf FFT ocean |
//! | `deform_update` | `tork_deform` | cloth/soft-body state step |
//! | `foliage_bend` | `tork_foliage` | bending displacement field |
//! | `particle_integrate` | `tork_particle` | GPU particle integration |
//! | `gi_update` | `tork_gi` | irradiance update from colour/depth |
//! | `hiz_build` | `tork_hiz` | depth-pyramid build for occlusion |
//! | `postfx` | `tork_postfx` | post-processing chain |
//! | `upscale_fsr` | `tork_upscale` | FSR upscale (default backend) |
//!
//! Defaults follow engine rules: FSR is the default upscale
//! backend; XeSS is opt-in only and never appears unless explicitly
//! selected, and no FleX pass exists in the preset at all (physics
//! defaults to Jolt on the CPU side; FleX is never a default).
//! Godot's RenderingDevice is the one renderer these passes target.

use crate::error::Result;
use crate::graph::FrameGraph;
use crate::pass::{PassDesc, PrewarmPriority};
use crate::resource::ResourceDesc;

/// Upscale backend for the final pass. FSR is the default; XeSS is
/// an explicit opt-in (Intel Simplified licence, vendor path) and
/// is never selected implicitly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UpscaleBackend {
    #[default]
    Fsr,
    /// Opt-in only. Selecting this is a deliberate user/project
    /// decision, never a fallback.
    XeSsOptIn,
    /// No upscale pass (native resolution).
    None,
}

/// Configuration for [`standard_frame`]. Every module pass can be
/// switched off; the graph re-wires around disabled stages.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameConfig {
    /// Internal render resolution (before upscale).
    pub width: u32,
    pub height: u32,
    pub ocean: bool,
    /// Ocean FFT grid edge (power of two in `tork_ocean`).
    pub ocean_fft_size: u32,
    pub deform: bool,
    pub deform_items: u32,
    pub foliage: bool,
    /// Foliage bend-field cells.
    pub foliage_cells: u32,
    pub particles: bool,
    pub particle_count: u32,
    pub gi: bool,
    pub hiz: bool,
    pub postfx: bool,
    pub upscale: UpscaleBackend,
}

impl Default for FrameConfig {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            ocean: true,
            ocean_fft_size: 256,
            deform: true,
            deform_items: 65_536,
            foliage: true,
            foliage_cells: 16_384,
            particles: true,
            particle_count: 262_144,
            gi: true,
            hiz: true,
            postfx: true,
            upscale: UpscaleBackend::Fsr,
        }
    }
}

/// Build the standard Tork frame graph for `config`.
///
/// Imported resources are the buffers Godot's RenderingDevice owns
/// (scene colour/depth/velocity) plus persistent simulation state
/// (foliage bend field, particle state, deform state) that survives
/// across frames. Everything else is transient and aliasable.
pub fn standard_frame(config: &FrameConfig) -> Result<FrameGraph> {
    let (w, h) = (config.width.max(1), config.height.max(1));
    let mut graph = FrameGraph::new();

    let scene_color = graph.add_resource(
        ResourceDesc::texture("scene_color", w, h, 8).imported(),
    )?;
    let scene_depth = graph.add_resource(
        ResourceDesc::texture("scene_depth", w, h, 4).imported(),
    )?;
    let velocity = graph.add_resource(
        ResourceDesc::texture("velocity", w, h, 4).imported(),
    )?;

    // Simulation stages first: they feed the visible frame.
    let mut ocean_height = None;
    if config.ocean {
        let n = config.ocean_fft_size.max(1);
        let spectrum = graph.add_resource(ResourceDesc::buffer(
            "ocean_spectrum",
            n as u64 * n as u64 * 8,
        ))?;
        let height = graph.add_resource(ResourceDesc::texture("ocean_height", n, n, 4))?;
        graph.add_pass(
            PassDesc::new("ocean_spectrum", "gpu/shaders/ocean_spectrum.glsl")
                .module("tork_ocean")
                .workgroup([8, 8, 1])
                .extent2d(n, n)
                .write(spectrum)
                .priority(PrewarmPriority::Normal)
                .compile_estimate_ms(1.5),
        )?;
        graph.add_pass(
            PassDesc::new("ocean_ifft", "gpu/shaders/ocean_ifft.glsl")
                .module("tork_ocean")
                .workgroup([8, 8, 1])
                .extent2d(n, n)
                .read(spectrum)
                .write(height)
                .compile_estimate_ms(1.5),
        )?;
        ocean_height = Some(height);
    }

    if config.deform {
        let state = graph.add_resource(
            ResourceDesc::buffer("deform_state", config.deform_items as u64 * 32).imported(),
        )?;
        let mut pass = PassDesc::new("deform_update", "gpu/shaders/deform_update.glsl")
            .module("tork_deform")
            .workgroup([64, 1, 1])
            .extent1d(config.deform_items.max(1))
            .read_write(state);
        if let Some(height) = ocean_height {
            // Cloth/buoyancy sampling of the ocean surface.
            pass = pass.read(height);
        }
        graph.add_pass(pass)?;
    }

    let mut foliage_bend = None;
    if config.foliage {
        let bend = graph.add_resource(
            ResourceDesc::buffer("foliage_bend", config.foliage_cells as u64 * 16).imported(),
        )?;
        graph.add_pass(
            PassDesc::new("foliage_bend", "gpu/shaders/foliage_bend.glsl")
                .module("tork_foliage")
                .workgroup([64, 1, 1])
                .extent1d(config.foliage_cells.max(1))
                .read_write(bend)
                .priority(PrewarmPriority::High),
        )?;
        foliage_bend = Some(bend);
    }

    if config.particles {
        let state = graph.add_resource(
            ResourceDesc::buffer("particle_state", config.particle_count as u64 * 32)
                .imported(),
        )?;
        let mut pass = PassDesc::new("particle_integrate", "gpu/shaders/particle_integrate.glsl")
            .module("tork_particle")
            .workgroup([64, 1, 1])
            .extent1d(config.particle_count.max(1))
            .read_write(state)
            .priority(PrewarmPriority::High);
        if let Some(bend) = foliage_bend {
            // Particles pick up the same bend/wind field as foliage.
            pass = pass.read(bend);
        }
        graph.add_pass(pass)?;
    }

    // Lighting / visibility stages read the rendered scene.
    let mut gi_irradiance = None;
    if config.gi {
        let irradiance =
            graph.add_resource(ResourceDesc::texture("gi_irradiance", w / 2, h / 2, 8))?;
        graph.add_pass(
            PassDesc::new("gi_update", "gpu/shaders/gi_update.glsl")
                .module("tork_gi")
                .workgroup([8, 8, 1])
                .extent2d((w / 2).max(1), (h / 2).max(1))
                .read(scene_color)
                .read(scene_depth)
                .write(irradiance)
                .compile_estimate_ms(2.0),
        )?;
        gi_irradiance = Some(irradiance);
    }

    if config.hiz {
        // Half-resolution first mip; the harness chains the rest.
        let pyramid =
            graph.add_resource(ResourceDesc::texture("hiz_pyramid", w / 2, h / 2, 4))?;
        graph.add_pass(
            PassDesc::new("hiz_build", "gpu/shaders/hiz_downsample.glsl")
                .module("tork_hiz")
                .workgroup([8, 8, 1])
                .extent2d((w / 2).max(1), (h / 2).max(1))
                .read(scene_depth)
                .write(pyramid)
                .priority(PrewarmPriority::Critical),
        )?;
    }

    // Output chain: postfx (optional) then upscale (optional).
    // The upscale pass reads whichever stage produced the image.
    let mut image = scene_color;
    if config.postfx {
        let work = graph.add_resource(ResourceDesc::texture("postfx_work", w, h, 8))?;
        let mut pass = PassDesc::new("postfx", "gpu/shaders/postfx.glsl")
            .module("tork_postfx")
            .workgroup([8, 8, 1])
            .extent2d(w, h)
            .read(scene_color)
            .write(work)
            .priority(PrewarmPriority::High);
        if let Some(irradiance) = gi_irradiance {
            pass = pass.read(irradiance);
        }
        graph.add_pass(pass)?;
        image = work;
    }

    match config.upscale {
        UpscaleBackend::Fsr | UpscaleBackend::XeSsOptIn => {
            let output =
                graph.add_resource(ResourceDesc::texture("upscale_output", w, h, 8))?;
            let (name, shader) = match config.upscale {
                UpscaleBackend::Fsr => ("upscale_fsr", "gpu/shaders/upscale_fsr.glsl"),
                _ => ("upscale_xess_opt_in", "gpu/shaders/upscale_xess.glsl"),
            };
            graph.add_pass(
                PassDesc::new(name, shader)
                    .module("tork_upscale")
                    .workgroup([8, 8, 1])
                    .extent2d(w, h)
                    .read(image)
                    .read(scene_depth)
                    .read(velocity)
                    .write(output)
                    .priority(PrewarmPriority::Critical)
                    .compile_estimate_ms(3.0),
            )?;
        }
        UpscaleBackend::None => {}
    }

    Ok(graph)
}
