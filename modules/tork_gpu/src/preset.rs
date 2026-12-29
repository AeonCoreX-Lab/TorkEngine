//! The standard Tork frame graph preset: pass descriptors mirroring
//! the existing engine modules, wired in frame order.
//!
//! | Pass | Mirrors | Work |
//! |---|---|---|
//! | `ocean_spectrum` + `ocean_ifft` | `tork_ocean` | Tessendorf FFT ocean |
//! | `deform_update` | `tork_deform` | cloth/soft-body state step |
//! | `foliage_bend` | `tork_foliage` | bending displacement field |
//! | `particle_integrate` | `tork_particle` | GPU particle integration |
//! | `gi_update` | `tork_gi` | legacy screen-space irradiance gather |
//! | `gi_voxelise` + `gi_probe_classify_*` + `gi_cascade_*` +
//!   `gi_cascade_sample` | `tork_gi` | mesh voxelisation into SDF
//!   bricks, probe classification, top-down radiance-cascade
//!   trace/merge, screen sample (GiMode::Cascade) |
//! | `gi_brixel_inject` + `gi_brixel_cache_update` +
//!   `gi_brixel_probe_spawn` + `gi_brixel_probe_fill` +
//!   `gi_brixel_probe_project` + `gi_brixel_irradiance_update` +
//!   `gi_brixel_resolve` | `tork_gi` | two-level radiance-cache
//!   GI: lit-output injection into per-brick radiance texels,
//!   screen probes traced through the SDF bricks, SH irradiance
//!   cache emit/propagate, diffuse+specular resolve
//!   (GiMode::Brixel; shares `gi_voxelise` with Cascade) |
//! | `ssgi_raymarch` + `ssgi_denoise` | `tork_postfx` | SSGI
//!   hemisphere ray march + bilateral denoise (GiMode::Ssgi;
//!   CascadeSsgi/BrixelSsgi add both) |
//! | `hiz_build` | `tork_hiz` | depth-pyramid build for occlusion |
//! | `instance_cull` + `instance_scan` + `instance_compact` +
//!   `instance_clear_tail` | `tork_hiz` | GPU instancing:
//!   frustum + Hi-Z cull, prefix-sum scan, deterministic
//!   indirect-draw compaction (opt-in, `instancing`) |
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

/// Which GI path the frame runs — one interface, quality tiers
/// selectable per project/device at runtime (the scalability
/// ladder the roadmap records). Screen-space gather is the
/// cheap default; cascade GI is world-space (voxelised mesh +
/// radiance cascades); Brixel is the two-level radiance-cache
/// tier over the same voxelised bricks (screen probes + SH
/// irradiance cache); SSGI is the screen-space ray march; the
/// combined modes add SSGI detail on top of world-space bounce.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GiMode {
    #[default]
    ScreenSpace,
    Cascade,
    /// Brixelizer-style two-level radiance-cache GI.
    Brixel,
    Ssgi,
    CascadeSsgi,
    BrixelSsgi,
}

impl GiMode {
    pub fn uses_cascade(self) -> bool {
        matches!(self, GiMode::Cascade | GiMode::CascadeSsgi)
    }
    pub fn uses_brixel(self) -> bool {
        matches!(self, GiMode::Brixel | GiMode::BrixelSsgi)
    }
    /// Either world-space tier (both trace the voxelised SDF
    /// brick atlas and need a registered mesh).
    pub fn uses_world_gi(self) -> bool {
        self.uses_cascade() || self.uses_brixel()
    }
    pub fn uses_ssgi(self) -> bool {
        matches!(
            self,
            GiMode::Ssgi | GiMode::CascadeSsgi | GiMode::BrixelSsgi
        )
    }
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
    pub gi_mode: GiMode,
    /// Cascade levels (GiMode::Cascade*), clamped 1..=6.
    pub gi_levels: u32,
    /// Cascade bounds size in world units (x, y, z).
    pub gi_bounds_size: [f32; 3],
    pub gi_base_spacing: f32,
    pub gi_base_octa_res: u32,
    /// Allocated SDF bricks / registered triangles, for dispatch
    /// sizing of the voxelisation pass.
    pub gi_allocated_bricks: u32,
    pub gi_triangle_count: u32,
    /// Screen-probe tile edge in pixels (GiMode::Brixel*),
    /// clamped 4..=64; one probe per tile.
    pub gi_brixel_probe_tile: u32,
    /// Screen-probe octahedral resolution (GiMode::Brixel*),
    /// clamped 2..=16; 8 = 64 rays per probe.
    pub gi_brixel_octa_res: u32,
    pub hiz: bool,
    /// GPU instancing cull chain (tork_hiz::instance). Opt-in:
    /// needs registered instances, so the default frame (and the
    /// demo scene) does not dispatch it.
    pub instancing: bool,
    /// Registered instance count for dispatch sizing, clamped
    /// to the desktop tier cap (1,048,576).
    pub instance_count: u32,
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
            gi_mode: GiMode::ScreenSpace,
            gi_levels: 4,
            gi_bounds_size: [16.0, 8.0, 16.0],
            gi_base_spacing: 0.5,
            gi_base_octa_res: 4,
            gi_allocated_bricks: 1024,
            gi_triangle_count: 4096,
            gi_brixel_probe_tile: 16,
            gi_brixel_octa_res: 8,
            hiz: true,
            instancing: false,
            instance_count: 65_536,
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

    let scene_color =
        graph.add_resource(ResourceDesc::texture("scene_color", w, h, 8).imported())?;
    let scene_depth =
        graph.add_resource(ResourceDesc::texture("scene_depth", w, h, 4).imported())?;
    let velocity = graph.add_resource(ResourceDesc::texture("velocity", w, h, 4).imported())?;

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
            PassDesc::new("ocean_spectrum", "gpu/shaders/ocean_evolve.glsl")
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
        let mut pass = PassDesc::new("deform_update", "gpu/shaders/deform_stamp.glsl")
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
            ResourceDesc::buffer("particle_state", config.particle_count as u64 * 32).imported(),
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
        let half_w = (w / 2).max(1);
        let half_h = (h / 2).max(1);
        let irradiance =
            graph.add_resource(ResourceDesc::texture("gi_irradiance", half_w, half_h, 8))?;
        match config.gi_mode {
            GiMode::ScreenSpace => {
                graph.add_pass(
                    PassDesc::new("gi_update", "gpu/shaders/gi_update.glsl")
                        .module("tork_gi")
                        .workgroup([8, 8, 1])
                        .extent2d(half_w, half_h)
                        .read(scene_color)
                        .read(scene_depth)
                        .write(irradiance)
                        .compile_estimate_ms(2.0),
                )?;
            }
            GiMode::Cascade
            | GiMode::Brixel
            | GiMode::Ssgi
            | GiMode::CascadeSsgi
            | GiMode::BrixelSsgi => {
                let mut world_gi = None;
                if config.gi_mode.uses_cascade() {
                    // Plan math mirrors tork_gi::gpu_layout: spacing
                    // and octahedral resolution double per level.
                    let levels = config.gi_levels.clamp(1, 6);
                    let spacing0 = config.gi_base_spacing.max(1e-4);
                    let octa0 = config.gi_base_octa_res.clamp(2, 8);
                    let mut level_plans = Vec::new();
                    let (mut total_probes, mut total_rays) = (0u64, 0u64);
                    for level in 0..levels {
                        let spacing = spacing0 * (1u32 << level) as f32;
                        let octa = octa0 << level;
                        let dims = config
                            .gi_bounds_size
                            .map(|size| ((size.max(spacing) / spacing).floor() as u64 + 1).max(1));
                        let probes = dims[0] * dims[1] * dims[2];
                        let rays = probes * (octa as u64) * (octa as u64);
                        total_probes += probes;
                        total_rays += rays;
                        level_plans.push((probes, rays));
                    }
                    let triangles = graph.add_resource(
                        ResourceDesc::buffer(
                            "gi_triangles",
                            config.gi_triangle_count.max(1) as u64 * 128,
                        )
                        .imported(),
                    )?;
                    let atlas = graph.add_resource(
                        ResourceDesc::buffer(
                            "gi_brick_atlas",
                            config.gi_allocated_bricks.max(1) as u64 * 512 * 32,
                        )
                        .imported(),
                    )?;
                    let brick_index = graph.add_resource(
                        ResourceDesc::buffer("gi_brick_index", 65_536 * 4).imported(),
                    )?;
                    let config_buf = graph.add_resource(
                        ResourceDesc::buffer("gi_cascade_config", levels as u64 * 160).imported(),
                    )?;
                    let probes_buf = graph.add_resource(
                        ResourceDesc::buffer("gi_probes", total_probes * 16).imported(),
                    )?;
                    let rays_buf = graph.add_resource(
                        ResourceDesc::buffer("gi_rays", total_rays * 16).imported(),
                    )?;
                    let prev_rays = graph.add_resource(
                        ResourceDesc::buffer("gi_prev_rays", total_rays * 16).imported(),
                    )?;
                    graph.add_pass(
                        PassDesc::new("gi_voxelise", "gpu/shaders/gi_voxelise.glsl")
                            .module("tork_gi")
                            .workgroup([64, 1, 1])
                            .extent1d(config.gi_allocated_bricks.max(1) * 512)
                            .read(triangles)
                            .write(atlas)
                            .compile_estimate_ms(2.0),
                    )?;
                    for (level, (probes, _)) in level_plans.iter().enumerate() {
                        graph.add_pass(
                            PassDesc::new(
                                &format!("gi_probe_classify_{level}"),
                                "gpu/shaders/gi_probe_classify.glsl",
                            )
                            .module("tork_gi")
                            .workgroup([64, 1, 1])
                            .extent1d(*probes as u32)
                            .read(config_buf)
                            .read(brick_index)
                            .read(atlas)
                            .write(probes_buf)
                            .compile_estimate_ms(1.5),
                        )?;
                    }
                    // Top-down: each level merges the merged upper.
                    for level in (0..levels).rev() {
                        let rays = level_plans[level as usize].1;
                        graph.add_pass(
                            PassDesc::new(
                                &format!("gi_cascade_{level}"),
                                "gpu/shaders/gi_cascade.glsl",
                            )
                            .module("tork_gi")
                            .workgroup([64, 1, 1])
                            .extent1d(rays as u32)
                            .read(config_buf)
                            .read(brick_index)
                            .read(atlas)
                            .read(probes_buf)
                            .read(prev_rays)
                            .write(rays_buf)
                            .compile_estimate_ms(3.0),
                        )?;
                    }
                    let sample_target = if config.gi_mode.uses_ssgi() {
                        let tex = graph.add_resource(ResourceDesc::texture(
                            "cascade_gi",
                            half_w,
                            half_h,
                            8,
                        ))?;
                        world_gi = Some(tex);
                        tex
                    } else {
                        irradiance
                    };
                    graph.add_pass(
                        PassDesc::new("gi_cascade_sample", "gpu/shaders/gi_cascade_sample.glsl")
                            .module("tork_gi")
                            .workgroup([8, 8, 1])
                            .extent2d(half_w, half_h)
                            .read(config_buf)
                            .read(probes_buf)
                            .read(rays_buf)
                            .read(scene_depth)
                            .write(sample_target)
                            .compile_estimate_ms(2.0),
                    )?;
                }

                if config.gi_mode.uses_brixel() {
                    // Two-level radiance-cache GI over the same
                    // voxelised brick atlas the cascade tier
                    // traces (tork_gi::brixel_gpu_layout is the
                    // layout contract). Persistent cache buffers
                    // are imported: they survive across frames.
                    let bricks = config.gi_allocated_bricks.max(1) as u64;
                    let tile = config.gi_brixel_probe_tile.clamp(4, 64);
                    let octa = config.gi_brixel_octa_res.clamp(2, 16) as u64;
                    let probe_dims = [w.div_ceil(tile), h.div_ceil(tile)];
                    let probes = probe_dims[0] as u64 * probe_dims[1] as u64;
                    let triangles = graph.add_resource(
                        ResourceDesc::buffer(
                            "gi_triangles",
                            config.gi_triangle_count.max(1) as u64 * 128,
                        )
                        .imported(),
                    )?;
                    let atlas = graph.add_resource(
                        ResourceDesc::buffer("gi_brick_atlas", bricks * 512 * 32).imported(),
                    )?;
                    let brick_index = graph.add_resource(
                        ResourceDesc::buffer("gi_brick_index", 65_536 * 4).imported(),
                    )?;
                    let brick_list = graph.add_resource(
                        ResourceDesc::buffer("gi_brick_list", bricks * 16).imported(),
                    )?;
                    let config_buf = graph.add_resource(
                        ResourceDesc::buffer("gi_brixel_config", 8 * 16).imported(),
                    )?;
                    let radiance_cache = graph.add_resource(
                        ResourceDesc::buffer("gi_radiance_cache", bricks * 64 * 16).imported(),
                    )?;
                    let radiance_accum = graph.add_resource(
                        ResourceDesc::buffer("gi_radiance_accum", bricks * 64 * 16).imported(),
                    )?;
                    let sh_prev = graph.add_resource(
                        ResourceDesc::buffer("gi_sh_cache_prev", bricks * 9 * 16).imported(),
                    )?;
                    let sh_next = graph.add_resource(
                        ResourceDesc::buffer("gi_sh_cache_next", bricks * 9 * 16).imported(),
                    )?;
                    let sh_accum = graph.add_resource(
                        ResourceDesc::buffer("gi_sh_accum", bricks * 28 * 4).imported(),
                    )?;
                    let probe_info = graph.add_resource(
                        ResourceDesc::buffer("gi_screen_probe_info", probes * 32).imported(),
                    )?;
                    let probe_rays = graph.add_resource(
                        ResourceDesc::buffer("gi_screen_probe_rays", probes * octa * octa * 16)
                            .imported(),
                    )?;
                    graph.add_pass(
                        PassDesc::new("gi_voxelise", "gpu/shaders/gi_voxelise.glsl")
                            .module("tork_gi")
                            .workgroup([64, 1, 1])
                            .extent1d(config.gi_allocated_bricks.max(1) * 512)
                            .read(triangles)
                            .write(atlas)
                            .compile_estimate_ms(2.0),
                    )?;
                    graph.add_pass(
                        PassDesc::new("gi_brixel_inject", "gpu/shaders/gi_brixel_inject.glsl")
                            .module("tork_gi")
                            .workgroup([8, 8, 1])
                            .extent2d(w.div_ceil(4), h.div_ceil(4))
                            .read(config_buf)
                            .read(brick_index)
                            .read(scene_color)
                            .read(scene_depth)
                            .write(radiance_accum)
                            .compile_estimate_ms(1.5),
                    )?;
                    graph.add_pass(
                        PassDesc::new(
                            "gi_brixel_cache_update",
                            "gpu/shaders/gi_brixel_cache_update.glsl",
                        )
                        .module("tork_gi")
                        .workgroup([64, 1, 1])
                        .extent1d((bricks * 64) as u32)
                        .read(config_buf)
                        .read_write(radiance_cache)
                        .read_write(radiance_accum)
                        .compile_estimate_ms(1.5),
                    )?;
                    graph.add_pass(
                        PassDesc::new(
                            "gi_brixel_probe_spawn",
                            "gpu/shaders/gi_brixel_probe_spawn.glsl",
                        )
                        .module("tork_gi")
                        .workgroup([64, 1, 1])
                        .extent1d(probes as u32)
                        .read(config_buf)
                        .read(scene_depth)
                        .write(probe_info)
                        .compile_estimate_ms(1.5),
                    )?;
                    graph.add_pass(
                        PassDesc::new(
                            "gi_brixel_probe_fill",
                            "gpu/shaders/gi_brixel_probe_fill.glsl",
                        )
                        .module("tork_gi")
                        .workgroup([64, 1, 1])
                        .extent1d((probes * octa * octa) as u32)
                        .read(config_buf)
                        .read(brick_index)
                        .read(atlas)
                        .read(radiance_cache)
                        .read(sh_prev)
                        .read(probe_info)
                        .write(probe_rays)
                        .compile_estimate_ms(3.0),
                    )?;
                    graph.add_pass(
                        PassDesc::new(
                            "gi_brixel_probe_project",
                            "gpu/shaders/gi_brixel_probe_project.glsl",
                        )
                        .module("tork_gi")
                        .workgroup([64, 1, 1])
                        .extent1d(probes as u32)
                        .read(config_buf)
                        .read(brick_index)
                        .read(probe_info)
                        .read(probe_rays)
                        .write(sh_accum)
                        .compile_estimate_ms(2.0),
                    )?;
                    graph.add_pass(
                        PassDesc::new(
                            "gi_brixel_irradiance_update",
                            "gpu/shaders/gi_brixel_irradiance_update.glsl",
                        )
                        .module("tork_gi")
                        .workgroup([64, 1, 1])
                        .extent1d(bricks as u32)
                        .read(config_buf)
                        .read(brick_index)
                        .read(brick_list)
                        .read(sh_prev)
                        .read_write(sh_accum)
                        .write(sh_next)
                        .compile_estimate_ms(1.5),
                    )?;
                    let resolve_target = if config.gi_mode.uses_ssgi() {
                        let tex = graph.add_resource(ResourceDesc::texture(
                            "brixel_gi",
                            half_w,
                            half_h,
                            8,
                        ))?;
                        world_gi = Some(tex);
                        tex
                    } else {
                        irradiance
                    };
                    graph.add_pass(
                        PassDesc::new("gi_brixel_resolve", "gpu/shaders/gi_brixel_resolve.glsl")
                            .module("tork_gi")
                            .workgroup([8, 8, 1])
                            .extent2d(half_w, half_h)
                            .read(config_buf)
                            .read(brick_index)
                            .read(atlas)
                            .read(radiance_cache)
                            .read(sh_next)
                            .read(scene_depth)
                            .write(resolve_target)
                            .compile_estimate_ms(2.0),
                    )?;
                }
                if config.gi_mode.uses_ssgi() {
                    let history = graph.add_resource(
                        ResourceDesc::texture("ssgi_history", half_w, half_h, 8).imported(),
                    )?;
                    let raw =
                        graph.add_resource(ResourceDesc::texture("ssgi_raw", half_w, half_h, 8))?;
                    graph.add_pass(
                        PassDesc::new("ssgi_raymarch", "gpu/shaders/ssgi_raymarch.glsl")
                            .module("tork_postfx")
                            .workgroup([8, 8, 1])
                            .extent2d(half_w, half_h)
                            .read(scene_color)
                            .read(scene_depth)
                            .read(history)
                            .write(raw)
                            .compile_estimate_ms(2.5),
                    )?;
                    let mut denoise =
                        PassDesc::new("ssgi_denoise", "gpu/shaders/ssgi_denoise.glsl")
                            .module("tork_postfx")
                            .workgroup([8, 8, 1])
                            .extent2d(half_w, half_h)
                            .read(raw)
                            .read(scene_depth);
                    if let Some(world_tex) = world_gi {
                        denoise = denoise.read(world_tex);
                    }
                    graph.add_pass(denoise.write(irradiance).compile_estimate_ms(1.5))?;
                }
            }
        }
        gi_irradiance = Some(irradiance);
    }

    if config.hiz || config.instancing {
        // Half-resolution first mip; the harness chains the rest.
        let pyramid = graph.add_resource(ResourceDesc::texture("hiz_pyramid", w / 2, h / 2, 4))?;
        if config.hiz {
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
        if config.instancing {
            // GPU instancing chain (tork_hiz::instance): cull
            // (frustum + Hi-Z) -> scan -> compact -> clear tail.
            // Instance/indirect buffers are persistent and owned
            // by the renderer wiring, hence imported; flags and
            // group offsets are transient scratch.
            let count = config.instance_count.clamp(1, 1_048_576);
            let instances = graph.add_resource(
                ResourceDesc::buffer("instance_buffer", count as u64 * 64).imported(),
            )?;
            let flags =
                graph.add_resource(ResourceDesc::buffer("instance_flags", count as u64 * 4))?;
            let group_offsets = graph.add_resource(ResourceDesc::buffer(
                "instance_group_offsets",
                (count as u64 / 256 + 1) * 4,
            ))?;
            let indirect = graph.add_resource(
                ResourceDesc::buffer("indirect_commands", count as u64 * 20).imported(),
            )?;
            let visible_ids = graph
                .add_resource(ResourceDesc::buffer("visible_ids", count as u64 * 4).imported())?;
            graph.add_pass(
                PassDesc::new("instance_cull", "gpu/shaders/instance_cull.glsl")
                    .module("tork_hiz")
                    .workgroup([256, 1, 1])
                    .extent1d(count)
                    .read(instances)
                    .read(pyramid)
                    .write(flags)
                    .priority(PrewarmPriority::Critical),
            )?;
            graph.add_pass(
                PassDesc::new("instance_scan", "gpu/shaders/instance_scan.glsl")
                    .module("tork_hiz")
                    .workgroup([256, 1, 1])
                    .extent1d(256)
                    .read(flags)
                    .write(group_offsets)
                    .priority(PrewarmPriority::Critical),
            )?;
            graph.add_pass(
                PassDesc::new("instance_compact", "gpu/shaders/instance_compact.glsl")
                    .module("tork_hiz")
                    .workgroup([256, 1, 1])
                    .extent1d(count)
                    .read(instances)
                    .read(flags)
                    .read(group_offsets)
                    .write(indirect)
                    .write(visible_ids)
                    .priority(PrewarmPriority::Critical),
            )?;
            graph.add_pass(
                PassDesc::new(
                    "instance_clear_tail",
                    "gpu/shaders/instance_clear_tail.glsl",
                )
                .module("tork_hiz")
                .workgroup([256, 1, 1])
                .extent1d(count)
                .read(group_offsets)
                .write(indirect)
                .write(visible_ids)
                .priority(PrewarmPriority::Critical),
            )?;
        }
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
            let output = graph.add_resource(ResourceDesc::texture("upscale_output", w, h, 8))?;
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
