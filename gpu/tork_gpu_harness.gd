class_name TorkGpuHarness
extends CompositorEffect
## TorkEngine GPU wiring harness: executes a pass list on Godot's
## RenderingDevice (the engine's one renderer).
##
## The pass list mirrors the `tork_gpu` Rust frame graph
## (modules/tork_gpu): each step is a compute dispatch with
## workgroup counts from ceiling division, and steps that read
## what an earlier step wrote carry `barrier_before`, which becomes
## `compute_list_add_barrier` — exactly the barrier steps
## `CompiledGraph` emits. Wired here:
##
##   hiz_downsample   (tork_hiz)      depth -> Hi-Z pyramid, level
##                                    by level, barrier per level
##   foliage_bend     (tork_foliage)  persistent bend-field update
##   particle_integrate (tork_particle) unified SoA pool
##                                    (position+size / velocity+age /
##                                    lifetime-alpha-seed buffers,
##                                    analytic colliders, full force
##                                    set); reads the bend field, so a
##                                    barrier precedes it
##   instance_cull/scan/compact/clear_tail (tork_hiz) GPU
##                                    instancing: frustum + Hi-Z
##                                    cull of registered instances
##                                    against the pyramid above,
##                                    deterministic indirect-draw
##                                    compaction (tork_instancing_rd.gd;
##                                    off by default, register with
##                                    register_instances)
##   atmosphere_sky   (tork_postfx)   Hillaire LUT builds
##                                    (transmittance -> multi-scatter
##                                    -> sky-view, barrier per LUT)
##                                    on sun/parameter change only,
##                                    then per-frame compositing:
##                                    linear_depth (reverse-Z ->
##                                    ray km, 0 = sky) -> apply
##                                    (aerial + sky + sun disc)
##                                    -> blit back into colour
##   mlab_oit         (tork_postfx)   moment-based OIT over
##                                    registered transparent
##                                    fragments (clear ->
##                                    accumulate -> resolve ->
##                                    composite -> blit); optional
##                                    tier, off by default, sorted
##                                    alpha stays the baseline
##
## GI paths (runtime toggles, off by default):
##   gi_update        legacy screen-space interval gather
##   gi_voxelise -> gi_probe_classify -> gi_cascade (top-down)
##     -> gi_cascade_sample   Brixelizer-style brick SDF +
##     3D radiance cascades over a mesh registered with
##     set_gi_mesh() (tork_gi CPU solver is the ground truth)
##   gi_voxelise -> gi_brixel_inject -> gi_brixel_cache_update
##     -> gi_brixel_probe_spawn/fill/project ->
##     gi_brixel_irradiance_update -> gi_brixel_resolve
##     two-level radiance-cache GI over the same bricks:
##     lit-output injection into per-brick radiance texels,
##     screen probes traced through the SDF, SH irradiance
##     cache (tork_gi::BrixelGi is the CPU ground truth).
##     Alternative world tier to cascade; if both are enabled
##     brixel runs (one world tier per frame).
##   ssgi_raymarch -> ssgi_denoise   screen-space GI ray march
##     with temporal accumulation + bilateral denoise
##     (tork_postfx CPU solver is the ground truth); runs alone
##     or added on top of cascade GI.
##
## Measured GI cost (measure_gi_cost): the GI pass segment is
## bracketed with RenderingDevice timestamp markers and fed to
## tork_gi_cost.gd, which summarises per-mode median/p95 and
## emits the tork_gi_cost JSON document the Rust calibration
## layer (tork_gpu::gi_cost) and the editor Render dock read.
## Adapter-derived provenance keeps lavapipe CI numbers from
## ever reading as real-GPU performance.
##
## FSR is the default upscale backend; XeSS is opt-in only and
## never configured here. Proof levels per pass are stated in
## docs/gpu-wiring.md; do not claim a device run from SPIR-V
## compile or lavapipe dispatch alone.

## Directory holding the .glsl compute shaders (Godot #[compute]
## import marker convention, as in examples/fsr_compositor).
@export var shader_dir: String = "res://shaders"
@export var enable_hiz: bool = true
@export var enable_foliage: bool = true
@export var enable_particles: bool = true
## Standard-frame passes wired 2026-12-27 (ocean/deform/GI/postfx/
## FSR). Off by default so existing scenes keep their cost; turn on
## per project (two-tier module rule: runtime toggle, no rebuild).
@export var enable_atmosphere: bool = false
## Moment-based OIT (MLAB) over fragments registered with
## register_mlab_fragments(). Optional tier, off by default:
## sorted alpha is the baseline, and the same transparents
## must not also draw through the sorted path or they
## composite twice. Moments+accum cost 36 bytes/pixel.
@export var enable_mlab: bool = false
@export var enable_ocean: bool = false
@export var enable_deform: bool = false
@export var enable_gi: bool = false
## World-space GI: voxelised mesh + radiance cascades. Requires
## enable_gi and a mesh registered via set_gi_mesh(); falls back
## to the legacy gi_update gather (with an error log) when no
## mesh is registered or the plan exceeds the GPU caps.
@export var enable_gi_cascade: bool = false:
	set(value):
		enable_gi_cascade = value
		_refresh_buffer_needs()
## Two-level radiance-cache GI (Brixelizer-style). Requires
## enable_gi and a mesh registered via set_gi_mesh(); falls back
## to the legacy gi_update gather (with an error log) when no
## mesh is registered or the plan exceeds the GPU caps. Takes
## precedence over enable_gi_cascade when both are set.
@export var enable_gi_brixel: bool = false:
	set(value):
		enable_gi_brixel = value
		_refresh_buffer_needs()
## Screen-space GI ray march + denoise. Requires enable_gi.
@export var enable_ssgi: bool = false:
	set(value):
		enable_ssgi = value
		_refresh_buffer_needs()
@export var enable_postfx: bool = false
## GPU instancing cull (tork_hiz::instance): frustum + Hi-Z
## occlusion -> indirect draw compaction for instances
## registered with register_instances(). Off by default; the
## pyramid it tests against is this frame's (built post-opaque
## above), so results feed the next frame's submission — the
## standard one-frame-latency Hi-Z arrangement.
@export var enable_instancing: bool = false
@export var instancing_bias: float = 0.0
## 0 = off, 1 = frustum only, 2 = frustum + Hi-Z.
@export var instancing_mode: int = 2
## Indirect demo draw: after the instancing cull, draw the
## compacted command buffer into the scene colour/depth with
## one draw_list_draw_indirect, fetching per-instance records
## (centre+half-extent, colour; 32 bytes) from the BufferedVRAM
## consumer fed by register_draw_records(). Requires
## enable_instancing. Off by default.
@export var enable_indirect_draw: bool = false
## BufferedVRAM upload budget per frame in bytes; -1 uploads
## everything dirty. Deferred ranges stay dirty for the slot's
## next turn, exactly as tork_vram plans them.
@export var vram_upload_budget: int = -1
@export var enable_upscale_fsr: bool = false
## FSR 3.1 SDK dispatch (TorkFsrUpscaler GDExtension +
## patches/0002 driver callback) instead of the own-shader
## upscale_fsr pass. Requires the branded binary and the
## extension installed; falls back to the shader pass when
## either is missing or a dispatch fails. FSR is the default
## upscale backend; XeSS is never a default.
@export var enable_fsr_sdk: bool = false
@export var fsr_sdk_debug: bool = false
## Android/other mobile: the SDK temporal dispatch is explicit
## per-project opt-in only (tork_upscale::policy + dispatch_gate);
## without this acknowledgement the phone-verified shader pass
## runs and the reason is logged + reported in get_fsr_stats().
## Desktop/console need no opt-in. XeSS is never a default and
## is not configured here.
@export var fsr_sdk_mobile_opt_in: bool = false
## True only when the camera projection really is jittered by
## the Halton offset passed to the dispatch. Godot's compositor
## cannot jitter the projection from here, so the honest default
## is false: the dispatch then receives a zero jitter offset
## instead of accumulating samples at positions they were never
## rendered at.
@export var fsr_sdk_jitter_applied: bool = false

@export_group("Ocean FFT")
@export var ocean_size: int = 128
@export var ocean_patch_size: float = 120.0
@export var ocean_choppiness: float = 1.2
@export var ocean_amplitude: float = 1.0
@export var ocean_wind_speed: float = 12.0
@export var ocean_wind_dir: Vector2 = Vector2(1.0, 0.3)

@export_group("Deform field")
@export var deform_size: int = 512
@export var deform_max_depth: float = 0.5

@export_group("GI / postfx / FSR")
## GI resolution divisor: 2 = half res (desktop), 4 = quarter
## res (mobile tier; GI is low-frequency, quarter res is enough).
@export var gi_divisor: int = 2
@export var gi_intensity: float = 0.35
@export var gi_radius_px: float = 64.0
@export var postfx_gi_strength: float = 0.6
@export var postfx_sharpness: float = 0.5
@export var postfx_contact_strength: float = 0.35
## Use the Forward+ normal/roughness buffer when available;
## otherwise (Mobile renderer) normals are reconstructed from
## depth derivatives in-shader.
## Bracket the GI segment with GPU timestamps and collect
## per-mode measured cost (tork_gi_cost.gd). Off by default:
## timestamp capture splits the compute list at the GI segment
## and is a profiling mode, not a shipping cost.
@export var measure_gi_cost: bool = false
## Samples discarded after each GI mode switch (pipeline
## compile, cache fill) before recording starts.
@export var gi_cost_warmup_frames: int = 3
@export var gi_use_normal_texture: bool = true:
	set(value):
		gi_use_normal_texture = value
		_refresh_buffer_needs()
@export_group("Cascade GI (Brixelizer + radiance cascades)")
@export var gi_bounds_min: Vector3 = Vector3(-8.0, -4.0, -8.0)
@export var gi_bounds_max: Vector3 = Vector3(8.0, 4.0, 8.0)
@export var gi_levels: int = 4
@export var gi_base_spacing: float = 0.5
@export var gi_base_octa_res: int = 4
@export var gi_base_interval: float = 0.5
@export var gi_background: Color = Color(0.02, 0.02, 0.02)
@export var gi_merge_fix: bool = true
@export var gi_bounce_strength: float = 1.0
@export var gi_hysteresis: float = 0.9
@export var gi_change_scale: float = 1.0
@export var gi_voxel_size: float = 0.125
@export_group("Brixel GI (two-level radiance cache)")
## Screen-probe tile edge in pixels: one probe per tile.
## 16 at 1080p = 120x68 probes x 64 rays; mobile tier uses 32.
@export var brixel_probe_tile: int = 16
@export var brixel_octa_res: int = 8
@export var brixel_max_distance: float = 32.0
@export var brixel_cache_blend: float = 0.5
@export var brixel_cache_decay: float = 0.98
@export var brixel_irradiance_hysteresis: float = 0.85
@export var brixel_irradiance_decay: float = 0.995
@export var brixel_propagate_fill: float = 0.5
@export var brixel_propagate_smoothing: float = 0.05
## Mirror-ray specular GI strength in the resolve pass.
## 0 = diffuse only (cheapest); roughness is not read, so this
## is a smooth-surface term, not a GGX lobe.
@export var brixel_specular_strength: float = 0.5
@export_group("SSGI")
@export var ssgi_radius: float = 2.0
@export var ssgi_rays_per_pixel: int = 4
@export var ssgi_steps_per_ray: int = 16
@export var ssgi_thickness: float = 0.2
@export var ssgi_intensity: float = 1.0
@export var ssgi_temporal_weight: float = 0.9
@export var ssgi_denoise_radius: int = 4
## Velocity-buffer-to-pixels scale for history reprojection.
## 0 = depth-rejection only (buffer units are renderer/project
## dependent, so the scale is explicit, never assumed).
@export var ssgi_velocity_scale: float = 0.0:
	set(value):
		ssgi_velocity_scale = value
		_refresh_buffer_needs()
@export_group("FSR")
@export var fsr_sharpness: float = 0.8
## Hi-Z pyramid level cap. Occlusion tests read coarse levels;
## building down to 1x1 costs a dispatch + barrier per level for
## levels nobody samples. Mobile tier caps at 4.
@export var hiz_max_levels: int = 99
## Simulation pass interval: 2 = foliage/particles/ocean/GI run
## every second frame with doubled dt (they are low-frequency;
## postfx/Hi-Z still run every frame). Mobile tier uses 2.
@export var sim_interval: int = 1
@export var camera_near: float = 0.1
@export var camera_far: float = 400.0

@export_group("Foliage bend field")
@export var foliage_grid: Vector2i = Vector2i(128, 128)
@export var foliage_origin: Vector2 = Vector2(-64.0, -64.0)
@export var foliage_cell_size: float = 1.0
@export var foliage_spring_k: float = 18.0
@export var foliage_damping: float = 2.5
@export var foliage_max_displacement: float = 1.5
## Up to 8 interactors: (world x, world z, radius, strength).
@export var interactors: PackedVector4Array = PackedVector4Array(
		[Vector4(0.0, 0.0, 3.0, 25.0)])

@export_group("Particles")
## Unified SoA pool (tork_particle::descriptor): three vec4
## buffers + collider records + 208-byte uniform block, stepped
## by particle_integrate.glsl mirroring step_packed on CPU.
@export var particle_count: int = 262144
@export var particle_gravity: float = -3.0
@export var particle_drag: float = 0.4
@export var particle_sway: float = 2.0
@export var emitter_pos: Vector3 = Vector3(0.0, 0.5, 0.0)
@export var emitter_dir: Vector3 = Vector3(0.0, 1.0, 0.0)
@export var emitter_speed: float = 2.2
@export var emitter_spread: float = 0.35
@export var emitter_lifetime: float = 3.5
@export var emitter_lifetime_jitter: float = 0.4
@export var emitter_start_size: float = 0.1
@export var particle_wind: Vector3 = Vector3.ZERO
@export var particle_curl_strength: float = 0.0
@export var particle_curl_scale: float = 0.5
@export var particle_attractor_on: bool = false
@export var particle_attractor_pos: Vector3 = Vector3.ZERO
@export var particle_attractor_strength: float = 0.0
@export var particle_respawn: bool = true
@export var particle_seed: int = 42
@export var particle_collision_radius_scale: float = 0.5
## Analytic colliders (max 16 records; harness exposes a ground
## plane + one sphere/container, the shader/CPU contract takes
## any list up to the cap).
@export var particle_ground_on: bool = true
@export var particle_ground_y: float = 0.0
@export var particle_ground_restitution: float = 0.45
@export var particle_ground_friction: float = 0.3
@export var particle_sphere_on: bool = false
@export var particle_sphere_center: Vector3 = Vector3.ZERO
@export var particle_sphere_radius: float = 1.0
@export var particle_sphere_container: bool = false
@export var particle_sphere_restitution: float = 0.6
@export var particle_sphere_friction: float = 0.2

@export_group("Atmosphere (Hillaire LUTs)")
## LUTs rebuild only when sun/altitude/sizes change (dirty
## signature), never per frame. Earth parameters are compiled
## into the shader (AtmosphereParams::default). With
## atmosphere_composite on (default), each frame also runs
## linear_depth (Godot reverse-Z -> ray km, 0 = sky) ->
## apply (aerial perspective on geometry, sky-view + sun
## disc on sky pixels) -> blit back into the colour buffer,
## post-opaque before postfx/FSR. Turn compositing off to
## use the LUTs from sky materials only
## (get_atmosphere_luts). camera_near/camera_far exports
## must match the scene camera for the depth conversion.
@export var atmosphere_sun_dir: Vector3 = Vector3(0.0, 0.8660254, 0.5)
@export var atmosphere_camera_alt_km: float = 0.0
@export var atmosphere_sun_intensity: float = 10.0
@export var atmosphere_transmittance_size: Vector2i = Vector2i(128, 32)
@export var atmosphere_multi_scatter_size: Vector2i = Vector2i(16, 16)
@export var atmosphere_sky_view_size: Vector2i = Vector2i(96, 48)
@export var atmosphere_composite: bool = true
## Apply march steps (tier budget: mobile 8, balanced 12,
## desktop 16 = parity default).
@export var atmosphere_apply_steps: int = 16

@export_group("MLAB OIT (optional tier)")
## Depth warp range (view metres) + overestimation bias,
## mirroring tork_postfx::mlab::MlabParams. Fragment cap is
## the tier budget lever (mobile 65536, balanced 262144,
## desktop 1048576); excess fragments are reported in
## get_mlab_stats().overflow, never silently dropped.
@export var mlab_near: float = 0.1
@export var mlab_far: float = 1000.0
@export var mlab_overestimation: float = 0.0
@export var mlab_max_fragments: int = 262144

var _rd: RenderingDevice
var _pipelines: Dictionary = {} # pass name -> pipeline RID
var _shaders: Dictionary = {} # pass name -> shader RID

var _bend_buffer: RID
var _interactor_buffer: RID
var _foliage_uniform_set: RID
var _particle_pos_buffer: RID
var _particle_vel_buffer: RID
var _particle_meta_buffer: RID
var _particle_collider_buffer: RID
var _particle_uniform_buffer: RID
var _particle_uniform_set: RID
var _atmo_transmittance: RID
var _atmo_multi_scatter: RID
var _atmo_sky_view: RID
var _atmo_dummy: RID
var _atmo_signature: String = ""
var _atmo_builds: int = 0
var _atmo_linear_depth: RID
var _atmo_work: RID
var _atmo_frame_size: Vector2i = Vector2i.ZERO
var _atmo_composites: int = 0
var _mlab_fragment_buffer: RID
var _mlab_moment_buffer: RID
var _mlab_accum_buffer: RID
var _mlab_work: RID
var _mlab_size: Vector2i = Vector2i.ZERO
var _mlab_capacity: int = 0
var _mlab_fragment_count: int = 0
var _mlab_overflow: int = 0
var _mlab_dispatches: int = 0
var _mlab_pending: PackedByteArray = PackedByteArray()
var _mlab_pending_count: int = -1

var _hiz_textures: Array[RID] = []
var _hiz_sizes: Array[Vector2i] = []
var _hiz_uniform_sets: Array[RID] = []
var _hiz_source_size: Vector2i = Vector2i.ZERO
var _cached_depth: RID

# --- standard-frame pass resources (2026-12-27 wiring) ---
var _set_cache: Dictionary = {}
var _gi_texture: RID
var _gi_size: Vector2i = Vector2i.ZERO
var _postfx_work: RID
var _fsr_sharpened: RID
var _fsr_reactive: RID
var _fsr_dilated_depth: RID
var _fsr_dilated_motion: RID
var _fsr_reconstructed_depth: RID
var _fsr_sdk: Object
var _fsr_sdk_size: Vector2i = Vector2i.ZERO
var _fsr_sdk_frame: int = 0
var _fsr_sdk_failed: bool = false
var _fsr_sdk_params: Dictionary = {}
var _fsr_sdk_dispatches: int = 0
var _fsr_fallback_reason: String = ""
var _fsr_fallback_logged: String = ""
var _work_size: Vector2i = Vector2i.ZERO
var _deform_texture: RID
var _deform_stamps: Array = [] # Vector4 center_xy, radius, depth + darken in w2
var _deform_stamp_darkens: Array[float] = []
var _ocean_h0: RID
var _ocean_spectra: Array[RID] = []
var _ocean_spatial: Array[RID] = []
var _ocean_ping: Array[RID] = []
var _ocean_displacement: RID
var _ocean_normal: RID
var _ocean_built_size: int = 0

# --- cascade GI / SSGI resources ---
var _camera_ubo: RID
var _cascade_gi_texture: RID
var _ssgi_textures: Array[RID] = []
var _ssgi_history_index: int = 0
var _ssgi_frame: int = 0
var _ssgi_reset: bool = true
var _gi_tri_buffer: RID
var _gi_brick_index_buffer: RID
var _gi_brick_list_buffer: RID
var _gi_atlas_buffer: RID
var _gi_config_buffer: RID
var _gi_probe_buffer: RID
var _gi_ray_buffer: RID
var _gi_prev_ray_buffer: RID
var _gi_ray_buffer_bytes: int = 0
var _gi_plan_levels: Array = [] # per-level Dictionaries
var _gi_plan_signature: String = ""
var _gi_mesh_triangles: PackedFloat32Array = PackedFloat32Array()
var _gi_triangle_count: int = 0
var _gi_signed_mode: bool = true
var _gi_mesh_dirty: bool = false
var _gi_voxelise_pending: bool = false
var _gi_cascade_reset: bool = true
var _gi_cascade_frame: int = 0
var _gi_copy_after_frame: bool = false
var _gi_allocated_bricks: int = 0
var _gi_brick_dims: Vector3i = Vector3i.ZERO
var _gi_narrow_band: float = 0.0
var _gi_brick_signature: String = ""
# --- brixel GI resources ---
var _brixel_config_buffer: RID
var _brixel_radiance_cache: RID
var _brixel_radiance_accum: RID
var _brixel_sh_buffers: Array[RID] = []
var _brixel_sh_index: int = 0
var _brixel_sh_accum: RID
var _brixel_probe_info: RID
var _brixel_probe_rays: RID
var _brixel_signature: String = ""
var _brixel_probe_dims: Vector2i = Vector2i.ZERO
var _brixel_frame: int = 0
var _brixel_reset: bool = true

var _instancing = null # TorkInstancingRd, created on first use
var _instancing_tier: String = "desktop"
var _pending_instances: PackedByteArray = PackedByteArray()
var _pending_instance_count: int = -1
var _vram = null # TorkVramRd BufferedVRAM consumer (draw records)
var _indirect_draw = null # TorkIndirectDrawRd, created on first use
var _pending_draw_records: PackedByteArray = PackedByteArray()
var _pending_draw_record_count: int = -1
var _indirect_draw_stats := {"draws": 0, "last_upload_bytes": 0,
		"slot_busy_skips": 0, "last_commands": 0}

const GiCost := preload("res://tork_gi_cost.gd")
var _gi_cost = GiCost.new()
var _gi_cost_pending_modes: Array[String] = []
var _gi_cost_harvested_frame: int = -1
var _gi_cost_internal_size: Vector2i = Vector2i.ZERO
var _gi_cost_missed: int = 0

var _time: float = 0.0
var _frame_index: int = 0
var _last_interactors: PackedVector4Array = PackedVector4Array()
var _last_ticks_msec: int = 0


func _init() -> void:
	# After opaque geometry: depth is final, transparents still to come.
	effect_callback_type = EFFECT_CALLBACK_TYPE_POST_OPAQUE
	access_resolved_depth = true
	access_resolved_color = true
	# Motion vectors force a velocity buffer + previous-frame
	# vertex work every frame. Only the FSR passes read it, so
	# apply_tier enables it only when an FSR pass is on (the
	# mobile tier runs neither: v4 phone test paid for a buffer
	# nobody sampled).
	needs_motion_vectors = false
	needs_normal_roughness = false


## Optional buffers are only requested when a pass reads them:
## normal/roughness for cascade-sample/SSGI normals (Forward+
## only; Mobile falls back to depth derivatives), motion vectors
## for FSR or SSGI reprojection.
func _refresh_buffer_needs() -> void:
	needs_normal_roughness = gi_use_normal_texture \
			and (enable_gi_cascade or enable_gi_brixel or enable_ssgi)
	needs_motion_vectors = enable_upscale_fsr or enable_fsr_sdk \
			or (enable_ssgi and ssgi_velocity_scale > 0.0)


## Free every RenderingDevice resource. Call from the owning
## scene's _exit_tree when possible: at engine shutdown the
## RenderingDevice may already be gone, in which case there is
## nothing left to free through it.
func shutdown() -> void:
	if _rd == null or not is_instance_valid(_rd):
		return
	if RenderingServer.get_rendering_device() == null:
		_rd = null
		return
	_free_all()
	_rd = null


func _free_rid(rid: RID) -> void:
	if rid.is_valid():
		_rd.free_rid(rid)


func _free_all() -> void:
	# Module shutdowns first, in dependency order: indirect
	# draw's uniform sets reference the BufferedVRAM and
	# instancing buffers, and instancing sets reference the
	# harness Hi-Z textures. Freeing a referenced resource
	# auto-frees its uniform sets, so dependents go first or
	# teardown double-frees invalid RIDs.
	if _indirect_draw != null:
		_indirect_draw.shutdown()
		_indirect_draw = null
	if _vram != null:
		_vram.shutdown()
		_vram = null
	if _instancing != null:
		_instancing.shutdown()
		_instancing = null
	for rid in _hiz_uniform_sets:
		_free_rid(rid)
	for rid in _hiz_textures:
		_free_rid(rid)
	_hiz_uniform_sets.clear()
	_hiz_textures.clear()
	_hiz_sizes.clear()
	for rid in _set_cache.values():
		_free_rid(rid)
	_set_cache.clear()
	if _fsr_sdk != null:
		_fsr_sdk.destroy()
		_fsr_sdk = null
	for rid in _ssgi_textures:
		_free_rid(rid)
	_ssgi_textures.clear()
	for rid in _brixel_sh_buffers:
		_free_rid(rid)
	_brixel_sh_buffers.clear()
	for rid in [_gi_texture, _cascade_gi_texture, _camera_ubo,
			_gi_tri_buffer, _gi_brick_index_buffer, _gi_brick_list_buffer,
			_gi_atlas_buffer, _gi_config_buffer, _gi_probe_buffer,
			_gi_ray_buffer, _gi_prev_ray_buffer,
			_brixel_config_buffer, _brixel_radiance_cache,
			_brixel_radiance_accum, _brixel_sh_accum,
			_brixel_probe_info, _brixel_probe_rays,
			_postfx_work, _fsr_sharpened, _fsr_reactive,
			_fsr_dilated_depth, _fsr_dilated_motion,
			_fsr_reconstructed_depth,
			_deform_texture, _ocean_h0, _ocean_displacement, _ocean_normal]:
		_free_rid(rid)
	for rid in _ocean_spectra + _ocean_spatial + _ocean_ping:
		_free_rid(rid)
	_free_rid(_foliage_uniform_set)
	_free_rid(_particle_uniform_set)
	_free_rid(_bend_buffer)
	_free_rid(_interactor_buffer)
	for rid in [_particle_pos_buffer, _particle_vel_buffer,
			_particle_meta_buffer, _particle_collider_buffer,
			_particle_uniform_buffer, _atmo_transmittance,
			_atmo_multi_scatter, _atmo_sky_view, _atmo_dummy,
			_atmo_linear_depth, _atmo_work, _mlab_work,
			_mlab_fragment_buffer, _mlab_moment_buffer,
			_mlab_accum_buffer]:
		_free_rid(rid)
	for rid in _pipelines.values():
		_free_rid(rid)
	for rid in _shaders.values():
		_free_rid(rid)
	_pipelines.clear()
	_shaders.clear()


## Hi-Z pyramid level texture (level 0 = half resolution), for
## occlusion tests / debug views. Invalid until the first frame.
func get_hiz_texture(level: int) -> RID:
	if level >= 0 and level < _hiz_textures.size():
		return _hiz_textures[level]
	return RID()


func get_hiz_level_count() -> int:
	return _hiz_textures.size()


## Texel size of Hi-Z level `level` (level 0 = half res, ceiling
## division per level, matching tork_hiz::DepthPyramid).
func get_hiz_size(level: int) -> Vector2i:
	if level >= 0 and level < _hiz_sizes.size():
		return _hiz_sizes[level]
	return Vector2i.ZERO


## Register packed GPU instances (64-byte records,
## TorkInstancingRd.pack_instance) for the instancing cull.
## Safe before the first frame: the upload is queued until the
## RenderingDevice is known. Movement patches go through
## update_instances (dirty ranges only).
func register_instances(packed: PackedByteArray, count: int) -> void:
	_pending_instances = packed
	_pending_instance_count = count
	if _rd != null:
		_ensure_instancing()
		if _instancing != null:
			_instancing.upload_instances(packed, count)
			_pending_instance_count = -1


func update_instances(changed: PackedInt32Array,
		packed_all: PackedByteArray) -> int:
	if _instancing == null:
		return 0
	return _instancing.update_instances(changed, packed_all)


## Compacted indirect-draw buffer for draw_list_draw_indirect
## (20 bytes/command, zeroed tail), or invalid RID when
## instancing has not run.
func get_instancing_indirect_buffer() -> RID:
	if _instancing == null:
		return RID()
	return _instancing.indirect_buffer()


func get_instancing_visible_id_buffer() -> RID:
	if _instancing == null:
		return RID()
	return _instancing.visible_id_buffer()


## Synchronous readback of the last cull (tests/debug; stalls).
func debug_read_instancing() -> Dictionary:
	if _instancing == null:
		return {}
	return _instancing.readback()


## Register per-instance draw records (32-byte
## TorkIndirectDrawRd.pack_record entries, indexed by the
## instance_id in register_instances) into the BufferedVRAM
## consumer. Safe before the first frame: staging is queued
## until the RenderingDevice is known, then only dirty ranges
## upload per frame. Re-registering syncs through the mirror's
## byte-compare, so unchanged records upload nothing.
func register_draw_records(packed: PackedByteArray, count: int) -> void:
	_pending_draw_records = packed
	_pending_draw_record_count = count
	if _rd != null:
		_ensure_vram()
		if _vram != null:
			_vram.set_elements(packed, count)
			_pending_draw_record_count = -1


## Patch one draw record (movement/colour); the change dirties
## 32 bytes in every slot and uploads on each slot's next turn.
func update_draw_record(index: int, record: PackedByteArray) -> bool:
	if _vram == null:
		return false
	return _vram.write_element(index, record)


## Indirect-draw + BufferedVRAM counters for debug/tests:
## draws submitted, last frame's upload bytes, slot-busy skips
## (fence gate held the frame), last command count, and the
## mirror's cumulative stats.
func get_indirect_draw_stats() -> Dictionary:
	var stats: Dictionary = _indirect_draw_stats.duplicate()
	stats["vram"] = _vram.stats() if _vram != null else {}
	return stats


func _ensure_vram() -> void:
	if _vram != null or _rd == null:
		return
	var script := preload("res://tork_vram_rd.gd")
	_vram = script.new()
	var draw_script := preload("res://tork_indirect_draw_rd.gd")
	if not _vram.setup(_rd, draw_script.RECORD_BYTES, 3, 1024):
		_vram = null
		return
	if _pending_draw_record_count >= 0:
		_vram.set_elements(_pending_draw_records,
				_pending_draw_record_count)
		_pending_draw_record_count = -1


func _ensure_indirect_draw() -> void:
	if _indirect_draw != null or _rd == null:
		return
	var script := preload("res://tork_indirect_draw_rd.gd")
	_indirect_draw = script.new()
	if not _indirect_draw.setup(_rd):
		_indirect_draw = null


func _ensure_instancing() -> void:
	if _instancing != null or _rd == null:
		return
	var script := preload("res://tork_instancing_rd.gd")
	_instancing = script.new()
	_instancing.setup(_rd, shader_dir)
	_instancing.apply_tier(_instancing_tier)
	if _pending_instance_count >= 0:
		_instancing.upload_instances(_pending_instances,
				_pending_instance_count)
		_pending_instance_count = -1


## Persistent particle position+size SoA buffer (16 bytes per
## particle: xyz position, w size), for render-side instancing.
func get_particle_buffer() -> RID:
	return _particle_pos_buffer


## All unified SoA particle buffers by descriptor name:
## position_size / velocity_age / meta (16 bytes per particle
## each) plus colliders (48-byte records).
func get_particle_buffers() -> Dictionary:
	return {
		"position_size": _particle_pos_buffer,
		"velocity_age": _particle_vel_buffer,
		"meta": _particle_meta_buffer,
		"colliders": _particle_collider_buffer,
	}


## Hillaire LUT textures (rgba16f), invalid until the first
## atmosphere build dispatch. Sky materials sample sky_view;
## transmittance/multi_scatter are exposed for aerial terms.
func get_atmosphere_luts() -> Dictionary:
	return {
		"transmittance": _atmo_transmittance,
		"multi_scatter": _atmo_multi_scatter,
		"sky_view": _atmo_sky_view,
		"builds": _atmo_builds,
		"composites": _atmo_composites,
	}


## Pack one MLAB fragment record (32 bytes, mlab_gpu layout:
## x, y, depth m, alpha, r, g, b, pad as f32).
static func pack_mlab_fragment(x: int, y: int, depth: float,
		alpha: float, colour: Color) -> PackedByteArray:
	return PackedFloat32Array([
		float(x), float(y), depth, alpha,
		colour.r, colour.g, colour.b, 0.0,
	]).to_byte_array()


## Register this frame's transparent fragments for the MLAB
## tier (packed pack_mlab_fragment records). Safe before the
## first frame: the upload queues until the RenderingDevice
## is known. Counts past mlab_max_fragments are capped and
## reported as overflow in get_mlab_stats(). Call again when
## the transparent set changes; the last registration stays
## live until replaced (register an empty set to clear).
func register_mlab_fragments(packed: PackedByteArray,
		count: int) -> void:
	if count < 0 or packed.size() < count * 32:
		push_error("TorkGpu: MLAB fragment registration "
				+ "rejected (packed size < count*32)")
		return
	_mlab_pending = packed
	_mlab_pending_count = count
	if _rd != null:
		_upload_mlab_fragments()


func get_mlab_stats() -> Dictionary:
	return {
		"enabled": enable_mlab,
		"fragments": _mlab_fragment_count,
		"overflow": _mlab_overflow,
		"dispatches": _mlab_dispatches,
		"max_fragments": mlab_max_fragments,
		"buffer_bytes_per_pixel": 36,
	}


## Persistent foliage bend buffer (16 bytes per cell:
## displacement xz + velocity xz), for foliage vertex shaders.
func get_bend_buffer() -> RID:
	return _bend_buffer


func get_gi_texture() -> RID:
	return _gi_texture


func get_deform_texture() -> RID:
	return _deform_texture


func get_ocean_displacement() -> RID:
	return _ocean_displacement


func get_ocean_normal() -> RID:
	return _ocean_normal



## Register the world-space GI mesh: triangle soup positions
## (3 per triangle, world space, counter-clockwise outward),
## optional per-triangle albedo/emissive (empty = white/black).
## Computes angle-weighted corner pseudo-normals and packs the
## GPU triangle buffer layout (tork_gi::gpu_layout); upload and
## voxelisation happen on the next rendered frame. Signed mode
## needs a closed, consistently wound mesh; pass signed_mode =
## false for open shells. Returns false (and keeps any previous
## mesh) on invalid input.
func set_gi_mesh(positions: PackedVector3Array,
		albedos: PackedColorArray = PackedColorArray(),
		emissives: PackedColorArray = PackedColorArray(),
		signed_mode: bool = true) -> bool:
	if positions.is_empty() or positions.size() % 3 != 0:
		push_error("TorkGpu: GI mesh positions must be triangle soup")
		return false
	var triangle_count := positions.size() / 3
	if triangle_count > 262144:
		push_error("TorkGpu: GI mesh exceeds 262144 triangles")
		return false
	if (not albedos.is_empty() and albedos.size() != triangle_count) \
			or (not emissives.is_empty() and emissives.size() != triangle_count):
		push_error("TorkGpu: GI mesh material arrays must be per-triangle")
		return false
	# Face normals + angle-weighted corner pseudo-normals
	# (Baerentzen & Aanaes), keyed by exact vertex position.
	var face_normals: Array[Vector3] = []
	var corner_accum: Dictionary = {}
	for t in triangle_count:
		var a := positions[t * 3]
		var b := positions[t * 3 + 1]
		var c := positions[t * 3 + 2]
		var raw := (b - a).cross(c - a)
		if raw.length() <= 1e-12 or not (a.is_finite() and b.is_finite()
				and c.is_finite()):
			push_error("TorkGpu: GI mesh triangle %d degenerate/non-finite" % t)
			return false
		var face := raw.normalized()
		face_normals.append(face)
		var corners: Array[Vector3] = [a, b, c]
		for corner in 3:
			var p: Vector3 = corners[corner]
			var e1 := (corners[(corner + 1) % 3] - p).normalized()
			var e2 := (corners[(corner + 2) % 3] - p).normalized()
			var angle := acos(clampf(e1.dot(e2), -1.0, 1.0))
			corner_accum[p] = corner_accum.get(p, Vector3.ZERO) + face * angle
	var packed := PackedFloat32Array()
	packed.resize(triangle_count * 32)
	for t in triangle_count:
		var albedo := albedos[t] if not albedos.is_empty() else Color.WHITE
		var emissive := emissives[t] if not emissives.is_empty() else Color.BLACK
		var corners: Array[Vector3] = [positions[t * 3], positions[t * 3 + 1], positions[t * 3 + 2]]
		var albedo_components: Array[float] = [albedo.r, albedo.g, albedo.b]
		for corner in 3:
			var base := t * 32 + corner * 4
			packed[base] = corners[corner].x
			packed[base + 1] = corners[corner].y
			packed[base + 2] = corners[corner].z
			packed[base + 3] = albedo_components[corner]
			var accum: Vector3 = corner_accum[corners[corner]]
			var pseudo := accum.normalized() if accum.length() > 1e-12 \
					else face_normals[t]
			var nbase := t * 32 + 16 + corner * 4
			packed[nbase] = pseudo.x
			packed[nbase + 1] = pseudo.y
			packed[nbase + 2] = pseudo.z
			packed[nbase + 3] = 0.0
		packed[t * 32 + 12] = emissive.r
		packed[t * 32 + 13] = emissive.g
		packed[t * 32 + 14] = emissive.b
		packed[t * 32 + 15] = 0.0
		packed[t * 32 + 28] = face_normals[t].x
		packed[t * 32 + 29] = face_normals[t].y
		packed[t * 32 + 30] = face_normals[t].z
		packed[t * 32 + 31] = 0.0
	_gi_mesh_triangles = packed
	_gi_triangle_count = triangle_count
	_gi_signed_mode = signed_mode
	_gi_mesh_dirty = true
	_gi_cascade_reset = true
	_brixel_reset = true
	return true


func clear_gi_mesh() -> void:
	_gi_mesh_triangles = PackedFloat32Array()
	_gi_triangle_count = 0
	_gi_mesh_dirty = true
	_gi_cascade_reset = true
	_brixel_reset = true


## GI state for debug overlays / budget checks.
func get_gi_stats() -> Dictionary:
	var probes := 0
	var rays := 0
	for level in _gi_plan_levels:
		probes += level["probe_count"]
		rays += level["ray_count"]
	return {
		"cascade_enabled": enable_gi_cascade,
		"brixel_enabled": enable_gi_brixel,
		"ssgi_enabled": enable_ssgi,
		"triangles": _gi_triangle_count,
		"allocated_bricks": _gi_allocated_bricks,
		"brick_dims": _gi_brick_dims,
		"levels": _gi_plan_levels.size(),
		"probes": probes,
		"rays": rays,
		"cascade_frame": _gi_cascade_frame,
		"brixel_frame": _brixel_frame,
		"screen_probes": _brixel_probe_dims.x * _brixel_probe_dims.y,
		"ssgi_frame": _ssgi_frame,
	}

## Current GI mode name (tork_gpu::GiMode names), from the
## runtime toggles. "off" when GI is disabled.
func current_gi_mode_name() -> String:
	return GiCost.mode_name(enable_gi, enable_gi_cascade,
			enable_gi_brixel, enable_ssgi)


## Measured GI cost report (tork_gi_cost document as a
## Dictionary): per-mode median/p95 samples, adapter name and
## provenance. Empty modes until measure_gi_cost has run.
func get_gi_cost_report() -> Dictionary:
	_gi_cost.warmup_per_mode = maxi(gi_cost_warmup_frames, 0)
	var report: Dictionary = _gi_cost.report(
			RenderingServer.get_video_adapter_name(),
			_gi_cost_internal_size, _gi_allocated_bricks,
			_gi_triangle_count)
	report["missed_frames"] = _gi_cost_missed
	report["current_mode"] = current_gi_mode_name()
	return report


## The same report as the one-line JSON document the Rust
## calibration layer parses (GI_COST_JSON log line in CI).
func gi_cost_json() -> String:
	return JSON.stringify(get_gi_cost_report())


func reset_gi_cost_samples() -> void:
	_gi_cost.reset()
	_gi_cost_pending_modes.clear()
	_gi_cost_missed = 0


## Harvest the previous frame's GI timestamp markers, if the
## RenderingDevice has published a new captured frame. The
## mode queue aligns markers with the mode that produced
## them even though results arrive frames later.
func _harvest_gi_cost() -> void:
	if _rd == null or _gi_cost_pending_modes.is_empty():
		return
	var captured_frame := _rd.get_captured_timestamps_frame()
	if captured_frame == _gi_cost_harvested_frame:
		return
	var count := _rd.get_captured_timestamps_count()
	if count == 0:
		return
	var names: Array = []
	var gpu_times: Array = []
	var cpu_times: Array = []
	for i in count:
		names.append(_rd.get_captured_timestamp_name(i))
		gpu_times.append(_rd.get_captured_timestamp_gpu_time(i))
		cpu_times.append(_rd.get_captured_timestamp_cpu_time(i))
	var parsed: Dictionary = GiCost.parse_timestamps(
			names, gpu_times, cpu_times)
	if parsed.is_empty():
		return
	_gi_cost_harvested_frame = captured_frame
	var mode: String = _gi_cost_pending_modes.pop_front()
	_gi_cost.warmup_per_mode = maxi(gi_cost_warmup_frames, 0)
	_gi_cost.record(mode, float(parsed["gpu_ms"]),
			float(parsed["cpu_ms"]))


## Read back the GI texture and summarise it (mean/max/nonzero
## fraction). Debug/self-test only: call on the render thread
## (RenderingServer.call_on_render_thread), it stalls the GPU.
func debug_read_gi_texture() -> Dictionary:
	if _rd == null or not _gi_texture.is_valid() or _gi_size == Vector2i.ZERO:
		return {"mean": 0.0, "max": 0.0, "nonzero_fraction": 0.0}
	var data := _rd.texture_get_data(_gi_texture, 0)
	var pixels := _gi_size.x * _gi_size.y
	var sum := 0.0
	var peak := 0.0
	var nonzero := 0
	for i in pixels:
		var r := data.decode_half(i * 8)
		var g := data.decode_half(i * 8 + 2)
		var b := data.decode_half(i * 8 + 4)
		var luminance := 0.2126 * r + 0.7152 * g + 0.0722 * b
		sum += luminance
		peak = maxf(peak, luminance)
		if luminance > 0.001:
			nonzero += 1
	return {
		"mean": sum / float(maxi(pixels, 1)),
		"max": peak,
		"nonzero_fraction": float(nonzero) / float(maxi(pixels, 1)),
	}


## Read back the foliage/Hi-Z/particle/deform pass outputs and
## summarise them. Debug/self-test only: call on the render
## thread (RenderingServer.call_on_render_thread), it stalls the
## GPU. This is the per-pass proof surface — dispatching without
## error is not proof the passes produced the right data, so CI
## asserts these values on lavapipe (see docs/gpu-wiring.md).
## Particle/bend buffers are stride-sampled to bound readback
## cost at desktop counts; fractions are over the sample.
func debug_read_sim_stats() -> Dictionary:
	var stats := {
		"hiz_levels": _hiz_textures.size(),
		"hiz_coarsest": -1.0,
		"hiz_level0_max": -1.0,
		"bend_max_displacement": 0.0,
		"bend_nonzero_fraction": 0.0,
		"particle_alive_fraction": 0.0,
		"particle_mean_life": 0.0,
		"particle_min_y": 0.0,
		"deform_min_height": 0.0,
		"deform_max_darken": 0.0,
	}
	if _rd == null:
		return stats
	if not _hiz_textures.is_empty():
		var coarse := _rd.texture_get_data(_hiz_textures[-1], 0)
		if coarse.size() >= 4:
			stats["hiz_coarsest"] = coarse.decode_float(0)
		var level0 := _rd.texture_get_data(_hiz_textures[0], 0)
		var texels := _hiz_sizes[0].x * _hiz_sizes[0].y
		var peak := 0.0
		var stride := maxi(texels / 65536, 1)
		var i := 0
		while i < texels:
			peak = maxf(peak, level0.decode_float(i * 4))
			i += stride
		stats["hiz_level0_max"] = peak
	if _bend_buffer.is_valid():
		var data := _rd.buffer_get_data(_bend_buffer)
		var cells := foliage_grid.x * foliage_grid.y
		var stride := maxi(cells / 65536, 1)
		var sampled := 0
		var nonzero := 0
		var peak := 0.0
		var i := 0
		while i < cells:
			var disp := Vector2(data.decode_float(i * 16),
					data.decode_float(i * 16 + 4))
			peak = maxf(peak, disp.length())
			if disp.length() > 0.001:
				nonzero += 1
			sampled += 1
			i += stride
		stats["bend_max_displacement"] = peak
		stats["bend_nonzero_fraction"] = float(nonzero) / float(maxi(sampled, 1))
	if _particle_pos_buffer.is_valid() and _particle_vel_buffer.is_valid() \
			and _particle_meta_buffer.is_valid():
		# Unified SoA: alive = lifetime > 0 and age < lifetime;
		# mean remaining life and lowest alive y (ground
		# collision keeps it at/above the contact surface).
		var pos_data := _rd.buffer_get_data(_particle_pos_buffer)
		var vel_data := _rd.buffer_get_data(_particle_vel_buffer)
		var meta_data := _rd.buffer_get_data(_particle_meta_buffer)
		var stride := maxi(particle_count / 65536, 1)
		var sampled := 0
		var alive := 0
		var life_sum := 0.0
		var min_y := 1e9
		var i := 0
		while i < particle_count:
			var lifetime := meta_data.decode_float(i * 16)
			var age := vel_data.decode_float(i * 16 + 12)
			if lifetime > 0.0 and age < lifetime:
				alive += 1
				life_sum += lifetime - age
				min_y = minf(min_y, pos_data.decode_float(i * 16 + 4))
			sampled += 1
			i += stride
		stats["particle_alive_fraction"] = float(alive) / float(maxi(sampled, 1))
		stats["particle_mean_life"] = life_sum / float(maxi(alive, 1))
		stats["particle_min_y"] = min_y if alive > 0 else 0.0
	if _deform_texture.is_valid():
		var data := _rd.texture_get_data(_deform_texture, 0)
		var texels := deform_size * deform_size
		var stride := maxi(texels / 65536, 1)
		var min_height := 0.0
		var max_darken := 0.0
		var i := 0
		while i < texels:
			min_height = minf(min_height, data.decode_float(i * 8))
			max_darken = maxf(max_darken, data.decode_float(i * 8 + 4))
			i += stride
		stats["deform_min_height"] = min_height
		stats["deform_max_darken"] = max_darken
	return stats


## Read back the Hillaire LUTs and summarise them (specific
## texels + means). Debug/self-test only, render thread, stalls
## the GPU. Texels match the CPU fixture in
## modules/tork_postfx/tests/atmosphere_gpu_parity.rs when the
## exports hold the fixture values (budget sizes, sun elevation
## 60 degrees, altitude 0).
func debug_read_atmosphere_stats() -> Dictionary:
	var stats := {
		"builds": _atmo_builds,
		"composites": _atmo_composites,
		"trans_zenith": Vector3.ZERO,
		"trans_horizon": Vector3.ZERO,
		"ms_day": Vector3.ZERO,
		"sky_zenith": Vector3.ZERO,
		"sky_horizon": Vector3.ZERO,
		"sky_mean": 0.0,
	}
	if _rd == null:
		return stats
	var texel := func(tex: RID, size: Vector2i, x: int, y: int) -> Vector3:
		if not tex.is_valid():
			return Vector3.ZERO
		var data := _rd.texture_get_data(tex, 0)
		var idx := (clampi(y, 0, size.y - 1) * size.x
				+ clampi(x, 0, size.x - 1)) * 8
		return Vector3(data.decode_half(idx), data.decode_half(idx + 2),
				data.decode_half(idx + 4))
	stats["trans_zenith"] = texel.call(_atmo_transmittance,
			atmosphere_transmittance_size,
			atmosphere_transmittance_size.x - 1, 0)
	stats["trans_horizon"] = texel.call(_atmo_transmittance,
			atmosphere_transmittance_size,
			atmosphere_transmittance_size.x / 2, 0)
	stats["ms_day"] = texel.call(_atmo_multi_scatter,
			atmosphere_multi_scatter_size,
			atmosphere_multi_scatter_size.x - 2, 0)
	stats["sky_zenith"] = texel.call(_atmo_sky_view,
			atmosphere_sky_view_size, 0, atmosphere_sky_view_size.y - 1)
	stats["sky_horizon"] = texel.call(_atmo_sky_view,
			atmosphere_sky_view_size, 0, atmosphere_sky_view_size.y / 2)
	if _atmo_sky_view.is_valid():
		var data := _rd.texture_get_data(_atmo_sky_view, 0)
		var pixels := atmosphere_sky_view_size.x * atmosphere_sky_view_size.y
		var sum := 0.0
		for i in pixels:
			sum += data.decode_half(i * 8 + 4)
		stats["sky_mean"] = sum / float(maxi(pixels, 1))
	return stats


## Max stamps dispatched per frame; extra queued stamps wait for
## the next frame instead of growing the queue without bound
## (e.g. queueing while enable_deform is off).
const MAX_DEFORM_STAMPS_PER_FRAME := 256

## Queue one deformation stamp (mud/snow track, crater) for the
## next frame's deform pass. Center/radius in field texels.
## Returns false (and queues nothing) for non-finite input or a
## non-positive radius — the shader divides by the radius, so a
## bad stamp must never reach it. Depth/darken clamp in-shader
## to deform_max_depth / [0, 1].
func queue_deform_stamp(center_texel: Vector2, radius_texel: float,
		depth: float, darken: float) -> bool:
	if not (center_texel.is_finite() and is_finite(radius_texel)
			and is_finite(depth) and is_finite(darken)) \
			or radius_texel <= 0.0:
		push_error("TorkGpu: deform stamp rejected (non-finite or radius <= 0)")
		return false
	if _deform_stamps.size() >= MAX_DEFORM_STAMPS_PER_FRAME * 4:
		push_error("TorkGpu: deform stamp queue full, stamp dropped")
		return false
	_deform_stamps.append(Vector4(center_texel.x, center_texel.y, radius_texel, depth))
	_deform_stamp_darkens.append(darken)
	return true


func _make_texture(width: int, height: int,
		format: RenderingDevice.DataFormat,
		data: PackedByteArray = PackedByteArray()) -> RID:
	var fmt := RDTextureFormat.new()
	fmt.format = format
	fmt.width = maxi(width, 1)
	fmt.height = maxi(height, 1)
	fmt.usage_bits = RenderingDevice.TEXTURE_USAGE_SAMPLING_BIT \
			| RenderingDevice.TEXTURE_USAGE_STORAGE_BIT \
			| RenderingDevice.TEXTURE_USAGE_CAN_COPY_FROM_BIT
	if data.is_empty():
		return _rd.texture_create(fmt, RDTextureView.new())
	return _rd.texture_create(fmt, RDTextureView.new(), [data])


## Uniform-set cache keyed by pass + bound RIDs, so per-frame pass
## building never churns descriptor pools (Godot compositor docs).
func _cached_set(pass_name: String, uniforms: Array) -> RID:
	var key := pass_name
	for u in uniforms:
		key += "|" + str(u.get_ids())
	if _set_cache.has(key):
		return _set_cache[key]
	var set_rid := _rd.uniform_set_create(uniforms, _shaders[pass_name], 0)
	if set_rid.is_valid():
		_set_cache[key] = set_rid
	return set_rid


func _compile_compute(path: String) -> RID:
	var source_text := FileAccess.get_file_as_string(path)
	if source_text.is_empty():
		push_error("TorkGpu: cannot read shader %s" % path)
		return RID()
	# The .glsl files carry Godot's #[compute] import marker; the
	# runtime compiler wants raw GLSL.
	source_text = source_text.replace("#[compute]", "")
	# Samplerless texelFetch on texture2D needs the extension
	# declared; strict drivers (lavapipe, desktop Vulkan) reject
	# it otherwise even though some mobile drivers accept it.
	if source_text.contains("texture2D") \
			and not source_text.contains("GL_EXT_samplerless_texture_functions"):
		source_text = source_text.replace("#version 450",
				"#version 450\n#extension GL_EXT_samplerless_texture_functions : enable")
	var source := RDShaderSource.new()
	source.language = RenderingDevice.SHADER_LANGUAGE_GLSL
	source.source_compute = source_text
	var spirv := _rd.shader_compile_spirv_from_source(source)
	var error := spirv.get_stage_compile_error(RenderingDevice.SHADER_STAGE_COMPUTE)
	if not error.is_empty():
		push_error("TorkGpu: shader %s failed to compile: %s" % [path, error])
		return RID()
	return _rd.shader_create_from_spirv(spirv)


func _ensure_pipeline(pass_name: String, shader_file: String) -> bool:
	if _pipelines.has(pass_name):
		return true
	var shader := _compile_compute(shader_dir.path_join(shader_file))
	if not shader.is_valid():
		return false
	var pipeline := _rd.compute_pipeline_create(shader)
	if not pipeline.is_valid():
		_rd.free_rid(shader)
		return false
	_shaders[pass_name] = shader
	_pipelines[pass_name] = pipeline
	return true


func _uniform(binding: int, type: RenderingDevice.UniformType, rid: RID) -> RDUniform:
	var uniform := RDUniform.new()
	uniform.binding = binding
	uniform.uniform_type = type
	uniform.add_id(rid)
	return uniform


## Colour-buffer format differs per renderer: Forward+ renders
## RGBA16F, the Mobile renderer R10G10B10A2 (Godot internal
## rendering architecture docs). A storage-image shader must
## declare the matching format, so the blit-back pass picks its
## shader variant from the actual texture format instead of
## assuming Forward+. Returns [pass_name, shader_file].
func _blit_variant(color: RID) -> Array:
	var format := _rd.texture_get_format(color).format
	match format:
		RenderingDevice.DATA_FORMAT_A2B10G10R10_UNORM_PACK32, \
				RenderingDevice.DATA_FORMAT_A2R10G10B10_UNORM_PACK32:
			return ["upscale_blit_rgb10a2", "upscale_blit_rgb10a2.glsl"]
		RenderingDevice.DATA_FORMAT_R8G8B8A8_UNORM, \
				RenderingDevice.DATA_FORMAT_B8G8R8A8_UNORM:
			return ["upscale_blit_rgba8", "upscale_blit_rgba8.glsl"]
		_:
			return ["upscale_blit", "upscale_blit.glsl"]


## Collider records for the particle step, packed exactly as
## tork_particle::descriptor::pack_colliders: 3 vec4 per record
## (kind/response/restitution/friction, shape, rest_speed).
## Returns the record count (ground plane + optional sphere).
func _particle_collider_records() -> PackedFloat32Array:
	var records := PackedFloat32Array()
	if particle_ground_on:
		records.append_array(PackedFloat32Array([
			0.0, 0.0, particle_ground_restitution, particle_ground_friction,
			0.0, 1.0, 0.0, particle_ground_y,
			0.5, 0.0, 0.0, 0.0,
		]))
	if particle_sphere_on:
		records.append_array(PackedFloat32Array([
			2.0 if particle_sphere_container else 1.0, 0.0,
			particle_sphere_restitution, particle_sphere_friction,
			particle_sphere_center.x, particle_sphere_center.y,
			particle_sphere_center.z, maxf(particle_sphere_radius, 0.0),
			0.5, 0.0, 0.0, 0.0,
		]))
	return records


## Upload collider records + the 208-byte uniform block
## (descriptor::pack_uniforms layout, thirteen vec4s) for this
## frame's particle step. Returns the collider count for the
## push constants. Size curve is constant 1, alpha curve is
## the CPU fade-in-out default.
func _upload_particle_params(dt: float) -> int:
	var records := _particle_collider_records()
	var collider_count := records.size() / 12
	if collider_count > 0:
		_rd.buffer_update(_particle_collider_buffer, 0,
				records.size() * 4, records.to_byte_array())
	var seed := particle_seed & 0xFFFFFFFF
	var dir := emitter_dir.normalized() if emitter_dir.length() > 1e-6 \
			else Vector3.UP
	var uniforms := PackedFloat32Array([
		emitter_pos.x, emitter_pos.y, emitter_pos.z, 0.0,
		dir.x, dir.y, dir.z, emitter_speed,
		0.0, particle_gravity, 0.0, particle_drag,
		particle_wind.x, particle_wind.y, particle_wind.z,
		particle_curl_strength,
		particle_attractor_pos.x if particle_attractor_on else 0.0,
		particle_attractor_pos.y if particle_attractor_on else 0.0,
		particle_attractor_pos.z if particle_attractor_on else 0.0,
		particle_attractor_strength if particle_attractor_on else 0.0,
		emitter_lifetime, emitter_lifetime_jitter,
		emitter_start_size, emitter_spread,
		dt, _time, float(seed & 0xFFFFFF), float(particle_count),
		particle_curl_scale, 1.0 if particle_attractor_on else 0.0,
		float(seed & 0xFFFF), float((seed >> 16) & 0xFFFF),
		0.0, 0.33, 0.66, 1.0, # size curve t (constant 1)
		1.0, 1.0, 1.0, 1.0, # size curve v
		0.0, 0.2, 0.7, 1.0, # alpha curve t (fade in/out)
		0.0, 1.0, 1.0, 0.0, # alpha curve v
		particle_collision_radius_scale, float(collider_count),
		1.0 if particle_respawn else 0.0, particle_sway,
	])
	_rd.buffer_update(_particle_uniform_buffer, 0, 208,
			uniforms.to_byte_array())
	return collider_count


## Hillaire LUT textures + dummy bindings. Sizes clamp to the
## CPU LUT caps; textures recreate when sizes change.
func _ensure_atmosphere() -> bool:
	atmosphere_transmittance_size = Vector2i(
			clampi(atmosphere_transmittance_size.x, 2, 1024),
			clampi(atmosphere_transmittance_size.y, 2, 1024))
	atmosphere_multi_scatter_size = Vector2i(
			clampi(atmosphere_multi_scatter_size.x, 2, 256),
			clampi(atmosphere_multi_scatter_size.y, 2, 256))
	atmosphere_sky_view_size = Vector2i(
			clampi(atmosphere_sky_view_size.x, 4, 1024),
			clampi(atmosphere_sky_view_size.y, 4, 1024))
	if not _ensure_pipeline("atmosphere_sky", "atmosphere_sky.glsl"):
		return false
	if not _atmo_dummy.is_valid():
		_atmo_dummy = _make_texture(1, 1,
				RenderingDevice.DATA_FORMAT_R16G16B16A16_SFLOAT)
	var sizes := [atmosphere_transmittance_size,
			atmosphere_multi_scatter_size, atmosphere_sky_view_size]
	var textures := [_atmo_transmittance, _atmo_multi_scatter, _atmo_sky_view]
	for i in 3:
		if textures[i].is_valid():
			var fmt := _rd.texture_get_format(textures[i])
			if fmt.width == sizes[i].x and fmt.height == sizes[i].y:
				continue
			_free_rid(textures[i])
			textures[i] = RID()
		textures[i] = _make_texture(sizes[i].x, sizes[i].y,
				RenderingDevice.DATA_FORMAT_R16G16B16A16_SFLOAT)
		if not textures[i].is_valid():
			return false
		_atmo_signature = "" # force rebuild into the new texture
	_atmo_transmittance = textures[0]
	_atmo_multi_scatter = textures[1]
	_atmo_sky_view = textures[2]
	return _atmo_dummy.is_valid()


func _atmosphere_push(size: Vector2i, mode: float,
		camera: Dictionary = {}) -> PackedByteArray:
	# 24 f32 / 96 bytes, atmosphere_gpu::AtmospherePush layout.
	var sun := atmosphere_sun_dir.normalized() \
			if atmosphere_sun_dir.length() > 1e-6 else Vector3.UP
	var right: Vector3 = camera.get("right", Vector3.RIGHT)
	var up: Vector3 = camera.get("up", Vector3.UP)
	var forward: Vector3 = camera.get("forward", Vector3(0, 0, -1))
	return PackedFloat32Array([
		float(size.x), float(size.y), mode, atmosphere_camera_alt_km,
		sun.x, sun.y, sun.z, atmosphere_sun_intensity,
		0.0, 0.0, 0.0,
		float(clampi(atmosphere_apply_steps, 1, 64)),
		right.x, right.y, right.z,
		float(camera.get("tan_half_fov", 0.7673)),
		up.x, up.y, up.z, float(camera.get("aspect", 1.0)),
		forward.x, forward.y, forward.z, 0.0,
	]).to_byte_array()


## LUT build steps when the sun/altitude/size signature
## changed: transmittance (mode 0) -> barrier -> multi-scatter
## (mode 3) -> barrier -> sky-view (mode 1). Empty when the
## LUTs are current — rebuilds are parameter-change work, not
## per-frame work.
func _atmosphere_steps() -> Array:
	if not _ensure_atmosphere():
		return []
	var sun := atmosphere_sun_dir.normalized() \
			if atmosphere_sun_dir.length() > 1e-6 else Vector3.UP
	var signature := "%s|%f|%f|%s|%s|%s" % [sun,
			atmosphere_camera_alt_km, atmosphere_sun_intensity,
			atmosphere_transmittance_size,
			atmosphere_multi_scatter_size, atmosphere_sky_view_size]
	if signature == _atmo_signature:
		return []
	_atmo_signature = signature
	_atmo_builds += 1
	var steps: Array = []
	var builds := [
		[0.0, atmosphere_transmittance_size, _atmo_transmittance],
		[3.0, atmosphere_multi_scatter_size, _atmo_multi_scatter],
		[1.0, atmosphere_sky_view_size, _atmo_sky_view],
	]
	for i in builds.size():
		var mode: float = builds[i][0]
		var size: Vector2i = builds[i][1]
		var target: RID = builds[i][2]
		# The LUT being written binds the dummy in its sampled
		# slot: one resource must not be storage image and
		# sampled texture in the same dispatch.
		var uniform_set := _cached_set("atmosphere_sky", [
			_uniform(0, RenderingDevice.UNIFORM_TYPE_TEXTURE, _atmo_dummy),
			_uniform(1, RenderingDevice.UNIFORM_TYPE_TEXTURE,
					_atmo_dummy if mode == 1.0 else _atmo_sky_view),
			_uniform(2, RenderingDevice.UNIFORM_TYPE_TEXTURE, _atmo_dummy),
			_uniform(3, RenderingDevice.UNIFORM_TYPE_IMAGE, target),
			_uniform(4, RenderingDevice.UNIFORM_TYPE_TEXTURE,
					_atmo_dummy if mode == 0.0 else _atmo_transmittance),
			_uniform(5, RenderingDevice.UNIFORM_TYPE_TEXTURE,
					_atmo_dummy if mode == 3.0 else _atmo_multi_scatter),
		])
		steps.append(_step("atmosphere_sky", uniform_set,
				_atmosphere_push(size, mode),
				_groups(Vector3i(size.x, size.y, 1), Vector3i(8, 8, 1)),
				i > 0))
	return steps


## Full-res intermediates for frame compositing (r32f linear
## depth + rgba16f work), recreated on render-size change.
func _ensure_atmosphere_frame(internal_size: Vector2i) -> bool:
	if not _ensure_pipeline("linear_depth", "linear_depth.glsl"):
		return false
	if internal_size == _atmo_frame_size \
			and _atmo_linear_depth.is_valid() \
			and _atmo_work.is_valid():
		return true
	_free_rid(_atmo_linear_depth)
	_free_rid(_atmo_work)
	_atmo_linear_depth = _make_texture(internal_size.x,
			internal_size.y,
			RenderingDevice.DATA_FORMAT_R32_SFLOAT)
	_atmo_work = _make_texture(internal_size.x, internal_size.y,
			RenderingDevice.DATA_FORMAT_R16G16B16A16_SFLOAT)
	_atmo_frame_size = internal_size
	return _atmo_linear_depth.is_valid() and _atmo_work.is_valid()


## Per-frame atmosphere composite: linear_depth conversion
## (reverse-Z -> ray km, 0 = sky) -> apply (aerial + sky +
## sun disc) -> blit back into colour. Barriers: apply reads
## the converted depth and this frame's LUT builds; blit
## reads the apply work texture.
func _atmosphere_frame_steps(color: RID, depth: RID,
		camera: Dictionary, internal_size: Vector2i,
		barrier_before: bool) -> Array:
	if not _ensure_atmosphere() \
			or not _ensure_atmosphere_frame(internal_size):
		return []
	var blit := _blit_variant(color)
	if not _ensure_pipeline(blit[0], blit[1]):
		return []
	var groups := _groups(
			Vector3i(internal_size.x, internal_size.y, 1),
			Vector3i(8, 8, 1))
	var linear_set := _cached_set("linear_depth", [
		_uniform(0, RenderingDevice.UNIFORM_TYPE_TEXTURE, depth),
		_uniform(1, RenderingDevice.UNIFORM_TYPE_IMAGE,
				_atmo_linear_depth),
	])
	# 8 f32, atmosphere_gpu::LinearDepthPush layout. Sky
	# epsilon mirrors SKY_RAW_EPSILON in the Rust contract.
	var linear_push := PackedFloat32Array([
		float(internal_size.x), float(internal_size.y),
		maxf(camera_near, 0.001),
		maxf(camera_far, camera_near + 0.001),
		float(camera.get("tan_half_fov", 0.7673)),
		float(camera.get("aspect", 1.0)),
		0.000001, 0.0,
	]).to_byte_array()
	var apply_set := _cached_set("atmosphere_sky", [
		_uniform(0, RenderingDevice.UNIFORM_TYPE_TEXTURE, color),
		_uniform(1, RenderingDevice.UNIFORM_TYPE_TEXTURE,
				_atmo_sky_view),
		_uniform(2, RenderingDevice.UNIFORM_TYPE_TEXTURE,
				_atmo_linear_depth),
		_uniform(3, RenderingDevice.UNIFORM_TYPE_IMAGE, _atmo_work),
		_uniform(4, RenderingDevice.UNIFORM_TYPE_TEXTURE,
				_atmo_transmittance),
		_uniform(5, RenderingDevice.UNIFORM_TYPE_TEXTURE,
				_atmo_multi_scatter),
	])
	var blit_set := _cached_set(blit[0], [
		_uniform(0, RenderingDevice.UNIFORM_TYPE_TEXTURE, _atmo_work),
		_uniform(1, RenderingDevice.UNIFORM_TYPE_IMAGE, color),
	])
	_atmo_composites += 1
	return [
		_step("linear_depth", linear_set, linear_push, groups,
				barrier_before),
		_step("atmosphere_sky", apply_set,
				_atmosphere_push(internal_size, 2.0, camera),
				groups, true),
		_step(blit[0], blit_set, PackedByteArray(), groups, true),
	]


## MLAB buffers: fragment SSBO (capacity = tier cap), moment
## + accum SSBOs (36 bytes/pixel), rgba16f work texture.
## Recreated on render-size / cap change; a queued fragment
## registration uploads into the fresh buffer.
func _ensure_mlab(internal_size: Vector2i) -> bool:
	mlab_max_fragments = clampi(mlab_max_fragments, 1, 4194304)
	mlab_near = maxf(mlab_near, 0.001)
	mlab_far = maxf(mlab_far, mlab_near + 0.001)
	mlab_overestimation = clampf(mlab_overestimation, 0.0, 1.0)
	if not _ensure_pipeline("mlab_oit", "mlab_oit.glsl"):
		return false
	if internal_size == _mlab_size \
			and mlab_max_fragments == _mlab_capacity \
			and _mlab_moment_buffer.is_valid():
		return true
	for rid in [_mlab_fragment_buffer, _mlab_moment_buffer,
			_mlab_accum_buffer, _mlab_work]:
		_free_rid(rid)
	var pixels := internal_size.x * internal_size.y
	_mlab_fragment_buffer = _rd.storage_buffer_create(
			mlab_max_fragments * 32)
	_mlab_moment_buffer = _rd.storage_buffer_create(pixels * 24)
	_mlab_accum_buffer = _rd.storage_buffer_create(pixels * 12)
	_mlab_work = _make_texture(internal_size.x, internal_size.y,
			RenderingDevice.DATA_FORMAT_R16G16B16A16_SFLOAT)
	_mlab_size = internal_size
	_mlab_capacity = mlab_max_fragments
	_mlab_fragment_count = 0
	if not (_mlab_fragment_buffer.is_valid()
			and _mlab_moment_buffer.is_valid()
			and _mlab_accum_buffer.is_valid()
			and _mlab_work.is_valid()):
		return false
	if _mlab_pending_count >= 0:
		_upload_mlab_fragments()
	return true


func _upload_mlab_fragments() -> void:
	if _mlab_pending_count < 0:
		return
	if not _mlab_fragment_buffer.is_valid():
		return # stays pending until _ensure_mlab runs
	var count := mini(_mlab_pending_count, _mlab_capacity)
	_mlab_overflow = _mlab_pending_count - count
	if count > 0:
		_rd.buffer_update(_mlab_fragment_buffer, 0, count * 32,
				_mlab_pending.slice(0, count * 32))
	_mlab_fragment_count = count
	_mlab_pending_count = -1
	_mlab_pending = PackedByteArray()


## MLAB pass list: clear -> accumulate -> resolve ->
## composite -> blit, barrier between each (atomics settle
## before reads). No registered fragments = identity, so the
## whole tier costs nothing that frame.
func _mlab_steps(color: RID, internal_size: Vector2i,
		barrier_before: bool) -> Array:
	if not _ensure_mlab(internal_size):
		return []
	_upload_mlab_fragments()
	if _mlab_fragment_count <= 0:
		return []
	var blit := _blit_variant(color)
	if not _ensure_pipeline(blit[0], blit[1]):
		return []
	var set_rid := _cached_set("mlab_oit", [
		_uniform(0, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_mlab_fragment_buffer),
		_uniform(1, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_mlab_moment_buffer),
		_uniform(2, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_mlab_accum_buffer),
		_uniform(3, RenderingDevice.UNIFORM_TYPE_TEXTURE, color),
		_uniform(4, RenderingDevice.UNIFORM_TYPE_IMAGE, _mlab_work),
	])
	var pixels := internal_size.x * internal_size.y
	var pixel_groups := Vector3i(
			(pixels + 63) / 64, 1, 1)
	var fragment_groups := Vector3i(
			(_mlab_fragment_count + 63) / 64, 1, 1)
	var steps: Array = []
	for mode in 4:
		# 8 f32, mlab_gpu::MlabPush layout.
		var push := PackedFloat32Array([
			float(internal_size.x), float(internal_size.y),
			float(mode), float(_mlab_fragment_count),
			mlab_near, mlab_far, mlab_overestimation, 0.0,
		]).to_byte_array()
		steps.append(_step("mlab_oit", set_rid, push,
				pixel_groups if mode == 0 or mode == 3
					else fragment_groups,
				barrier_before if mode == 0 else true))
	var blit_set := _cached_set(blit[0], [
		_uniform(0, RenderingDevice.UNIFORM_TYPE_TEXTURE, _mlab_work),
		_uniform(1, RenderingDevice.UNIFORM_TYPE_IMAGE, color),
	])
	steps.append(_step(blit[0], blit_set, PackedByteArray(),
			_groups(Vector3i(internal_size.x, internal_size.y, 1),
					Vector3i(8, 8, 1)), true))
	_mlab_dispatches += 1
	return steps


func _ensure_simulation_buffers() -> bool:
	# Sanitise exports before they size allocations / push
	# constants: a zero/negative grid or particle count would
	# create empty buffers and dispatch zero work silently.
	foliage_grid = Vector2i(clampi(foliage_grid.x, 1, 1024),
			clampi(foliage_grid.y, 1, 1024))
	particle_count = clampi(particle_count, 1, 4194304)
	foliage_cell_size = maxf(foliage_cell_size, 0.01)
	var cells := foliage_grid.x * foliage_grid.y
	if (enable_foliage or enable_particles) and not _bend_buffer.is_valid():
		# Zero-filled: displacement and velocity start at rest.
		_bend_buffer = _rd.storage_buffer_create(cells * 16)
		_interactor_buffer = _rd.uniform_buffer_create(8 * 16)
		if not _bend_buffer.is_valid() or not _interactor_buffer.is_valid():
			return false
	if enable_foliage and not _foliage_uniform_set.is_valid():
		if not _ensure_pipeline("foliage_bend", "foliage_bend.glsl"):
			return false
		_foliage_uniform_set = _rd.uniform_set_create([
			_uniform(0, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, _bend_buffer),
			_uniform(1, RenderingDevice.UNIFORM_TYPE_UNIFORM_BUFFER, _interactor_buffer),
		], _shaders["foliage_bend"], 0)
		if not _foliage_uniform_set.is_valid():
			return false
	if enable_particles and not _particle_pos_buffer.is_valid():
		# Zero-filled SoA pool: lifetime = 0, so every slot
		# respawns from the emitter on frame one.
		_particle_pos_buffer = _rd.storage_buffer_create(particle_count * 16)
		_particle_vel_buffer = _rd.storage_buffer_create(particle_count * 16)
		_particle_meta_buffer = _rd.storage_buffer_create(particle_count * 16)
		# Collider records: 16 max x 48 bytes (descriptor cap).
		_particle_collider_buffer = _rd.storage_buffer_create(16 * 48)
		_particle_uniform_buffer = _rd.uniform_buffer_create(208)
		if not (_particle_pos_buffer.is_valid()
				and _particle_vel_buffer.is_valid()
				and _particle_meta_buffer.is_valid()
				and _particle_collider_buffer.is_valid()
				and _particle_uniform_buffer.is_valid()):
			return false
	if enable_particles and not _particle_uniform_set.is_valid():
		if not _ensure_pipeline("particle_integrate", "particle_integrate.glsl"):
			return false
		_particle_uniform_set = _rd.uniform_set_create([
			_uniform(0, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, _particle_pos_buffer),
			_uniform(1, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, _particle_vel_buffer),
			_uniform(2, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, _particle_meta_buffer),
			_uniform(3, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, _bend_buffer),
			_uniform(4, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, _particle_collider_buffer),
			_uniform(5, RenderingDevice.UNIFORM_TYPE_UNIFORM_BUFFER, _particle_uniform_buffer),
		], _shaders["particle_integrate"], 0)
		if not _particle_uniform_set.is_valid():
			return false
	return true


## (Re)build the Hi-Z pyramid textures and uniform sets when the
## render size or the depth buffer RID changes.
func _ensure_hiz(depth: RID, internal_size: Vector2i) -> bool:
	if not _ensure_pipeline("hiz_downsample", "hiz_downsample.glsl"):
		return false
	if internal_size == _hiz_source_size and depth == _cached_depth \
			and not _hiz_uniform_sets.is_empty():
		return true
	for rid in _hiz_uniform_sets:
		_free_rid(rid)
	_hiz_uniform_sets.clear()
	if internal_size != _hiz_source_size:
		for rid in _hiz_textures:
			_free_rid(rid)
		_hiz_textures.clear()
		_hiz_sizes.clear()
		# Ceiling division, matching tork_hiz::DepthPyramid: floor
		# would drop the last row/column of odd-sized sources and
		# the pyramid max would stop being conservative there.
		var size := Vector2i(maxi((internal_size.x + 1) / 2, 1),
				maxi((internal_size.y + 1) / 2, 1))
		while _hiz_textures.size() < maxi(hiz_max_levels, 1):
			var format := RDTextureFormat.new()
			format.format = RenderingDevice.DATA_FORMAT_R32_SFLOAT
			format.width = size.x
			format.height = size.y
			format.usage_bits = RenderingDevice.TEXTURE_USAGE_SAMPLING_BIT \
					| RenderingDevice.TEXTURE_USAGE_STORAGE_BIT \
					| RenderingDevice.TEXTURE_USAGE_CAN_COPY_FROM_BIT
			var texture := _rd.texture_create(format, RDTextureView.new())
			if not texture.is_valid():
				return false
			_hiz_textures.append(texture)
			_hiz_sizes.append(size)
			if size == Vector2i.ONE:
				break
			size = Vector2i(maxi((size.x + 1) / 2, 1), maxi((size.y + 1) / 2, 1))
		_hiz_source_size = internal_size
	for level in _hiz_textures.size():
		var src := depth if level == 0 else _hiz_textures[level - 1]
		var uniform_set := _rd.uniform_set_create([
			_uniform(0, RenderingDevice.UNIFORM_TYPE_TEXTURE, src),
			_uniform(1, RenderingDevice.UNIFORM_TYPE_IMAGE, _hiz_textures[level]),
		], _shaders["hiz_downsample"], 0)
		if not uniform_set.is_valid():
			return false
		_hiz_uniform_sets.append(uniform_set)
	_cached_depth = depth
	return true


## Ceiling-division workgroup count, mirroring
## tork_gpu::dispatch_groups.
func _groups(extent: Vector3i, workgroup: Vector3i) -> Vector3i:
	return Vector3i(
			int(ceil(float(extent.x) / float(workgroup.x))),
			int(ceil(float(extent.y) / float(workgroup.y))),
			int(ceil(float(extent.z) / float(workgroup.z))))


func _step(pass_name: String, uniform_set: RID, push: PackedByteArray,
		groups: Vector3i, barrier_before: bool) -> Dictionary:
	return {
		"name": pass_name,
		"pipeline": _pipelines[pass_name],
		"uniform_set": uniform_set,
		"push": push,
		"groups": groups,
		"barrier_before": barrier_before,
	}



func _ensure_screen_textures(internal_size: Vector2i) -> bool:
	var d := clampi(gi_divisor, 1, 8)
	var gi_size := Vector2i(maxi(internal_size.x / d, 1), maxi(internal_size.y / d, 1))
	if enable_gi and gi_size != _gi_size:
		_free_rid(_gi_texture)
		_free_rid(_cascade_gi_texture)
		for rid in _ssgi_textures:
			_free_rid(rid)
		_ssgi_textures.clear()
		_gi_texture = _make_texture(gi_size.x, gi_size.y,
				RenderingDevice.DATA_FORMAT_R16G16B16A16_SFLOAT)
		_cascade_gi_texture = _make_texture(gi_size.x, gi_size.y,
				RenderingDevice.DATA_FORMAT_R16G16B16A16_SFLOAT)
		for i in 2:
			_ssgi_textures.append(_make_texture(gi_size.x, gi_size.y,
					RenderingDevice.DATA_FORMAT_R16G16B16A16_SFLOAT))
		_ssgi_history_index = 0
		_ssgi_reset = true
		_gi_size = gi_size
		if not (_gi_texture.is_valid() and _cascade_gi_texture.is_valid()
				and _ssgi_textures[0].is_valid()
				and _ssgi_textures[1].is_valid()):
			return false
	if (enable_postfx or enable_upscale_fsr or enable_fsr_sdk) \
			and internal_size != _work_size:
		for rid in [_postfx_work, _fsr_sharpened, _fsr_reactive,
				_fsr_dilated_depth, _fsr_dilated_motion,
				_fsr_reconstructed_depth]:
			_free_rid(rid)
		_postfx_work = _make_texture(internal_size.x, internal_size.y,
				RenderingDevice.DATA_FORMAT_R16G16B16A16_SFLOAT)
		_fsr_sharpened = _make_texture(internal_size.x, internal_size.y,
				RenderingDevice.DATA_FORMAT_R16G16B16A16_SFLOAT)
		_fsr_reactive = _make_texture(internal_size.x, internal_size.y,
				RenderingDevice.DATA_FORMAT_R8_UNORM)
		# SDK shared resources at max render size (the harness
		# upscales NativeAA-style: render size == output size).
		_fsr_dilated_depth = _make_texture(internal_size.x, internal_size.y,
				RenderingDevice.DATA_FORMAT_R32_SFLOAT)
		_fsr_dilated_motion = _make_texture(internal_size.x, internal_size.y,
				RenderingDevice.DATA_FORMAT_R16G16_SFLOAT)
		_fsr_reconstructed_depth = _make_texture(
				internal_size.x, internal_size.y,
				RenderingDevice.DATA_FORMAT_R32_UINT)
		_work_size = internal_size
		_fsr_sdk_size = Vector2i.ZERO # recreate context at new size
		if not (_postfx_work.is_valid() and _fsr_sharpened.is_valid()
				and _fsr_reactive.is_valid()):
			return false
	return true


func _ensure_deform() -> bool:
	deform_size = clampi(deform_size, 1, 8192)
	deform_max_depth = maxf(deform_max_depth, 0.0)
	if not enable_deform or _deform_texture.is_valid():
		return true
	if not _ensure_pipeline("deform_stamp", "deform_stamp.glsl"):
		return false
	_deform_texture = _make_texture(deform_size, deform_size,
			RenderingDevice.DATA_FORMAT_R32G32_SFLOAT)
	return _deform_texture.is_valid()


## Quality tiers (phone test 2026-12-27: all passes at desktop
## sizes gave 8-9 FPS on a budget phone). Mobile keeps every
## pass but at phone sizes and drops the redundant FSR shader
## pass (postfx already sharpens; running both is two full-res
## passes + two blits). Balanced raises sizes; AllOn restores
## the original stress test. Runtime toggle, no rebuild.
func apply_tier(tier: String) -> void:
	_instancing_tier = tier
	if _instancing != null:
		_instancing.apply_tier(tier)
	match tier:
		"mobile":
			# v3 phone test: 12-16 FPS at the sizes below x2.
			# Halve every simulation field again; the visible
			# cost is Forward+ + full-res postfx, handled by
			# render scale/shadow settings in the test scene.
			particle_count = 8192
			ocean_size = 32
			deform_size = 128
			foliage_grid = Vector2i(24, 24)
			gi_divisor = 8
			brixel_probe_tile = 32
			hiz_max_levels = 4
			sim_interval = 2
			enable_upscale_fsr = false
			atmosphere_transmittance_size = Vector2i(128, 32)
			atmosphere_multi_scatter_size = Vector2i(16, 16)
			atmosphere_sky_view_size = Vector2i(96, 48)
			atmosphere_apply_steps = 8
			mlab_max_fragments = 65536
		"balanced":
			particle_count = 65536
			ocean_size = 64
			deform_size = 256
			foliage_grid = Vector2i(64, 64)
			gi_divisor = 4
			brixel_probe_tile = 24
			hiz_max_levels = 6
			sim_interval = 1
			enable_upscale_fsr = false
			atmosphere_transmittance_size = Vector2i(128, 32)
			atmosphere_multi_scatter_size = Vector2i(16, 16)
			atmosphere_sky_view_size = Vector2i(96, 48)
			atmosphere_apply_steps = 12
			mlab_max_fragments = 262144
		_:
			particle_count = 262144
			ocean_size = 128
			deform_size = 512
			foliage_grid = Vector2i(128, 128)
			gi_divisor = 2
			brixel_probe_tile = 16
			hiz_max_levels = 99
			sim_interval = 1
			enable_upscale_fsr = true
			atmosphere_transmittance_size = Vector2i(256, 64)
			atmosphere_multi_scatter_size = Vector2i(32, 32)
			atmosphere_sky_view_size = Vector2i(200, 100)
			atmosphere_apply_steps = 16
			mlab_max_fragments = 1048576
	# Optional buffers only when a pass samples them.
	_refresh_buffer_needs()
	# Force resource rebuild at the new sizes next frame.
	_ocean_built_size = 0
	_gi_size = Vector2i.ZERO
	_hiz_source_size = Vector2i.ZERO
	_cached_depth = RID()
	if _rd != null:
		for rid in [_bend_buffer, _particle_pos_buffer,
				_particle_vel_buffer, _particle_meta_buffer,
				_particle_collider_buffer, _particle_uniform_buffer,
				_foliage_uniform_set, _particle_uniform_set]:
			_free_rid(rid)
		_bend_buffer = RID()
		_particle_pos_buffer = RID()
		_particle_vel_buffer = RID()
		_particle_meta_buffer = RID()
		_particle_collider_buffer = RID()
		_particle_uniform_buffer = RID()
		_foliage_uniform_set = RID()
		_particle_uniform_set = RID()


## Deterministic Phillips-style h0(k) spectrum, generated once on
## CPU (Tessendorf 2001): complex Gaussian weighted by the Phillips
## spectrum. The evolve/IFFT/assemble stages run on GPU per frame.
func _ocean_h0_data(n: int) -> PackedByteArray:
	var data := PackedFloat32Array()
	data.resize(n * n * 4)
	var rng := RandomNumberGenerator.new()
	rng.seed = 0x70AC
	var wind := ocean_wind_dir.normalized()
	var l0 := ocean_wind_speed * ocean_wind_speed / 9.81
	for y in n:
		for x in n:
			var kx := (x if x < n / 2 else x - n) * TAU / ocean_patch_size
			var ky := (y if y < n / 2 else y - n) * TAU / ocean_patch_size
			var k := sqrt(kx * kx + ky * ky)
			var amp := 0.0
			if k > 1e-4:
				var align := absf(Vector2(kx, ky).normalized().dot(wind))
				amp = ocean_amplitude * exp(-1.0 / (k * l0 * k * l0)) \
						/ (k * k * k * k) * align * align
				amp = sqrt(maxf(amp, 0.0)) * 0.01
			var i := (y * n + x) * 4
			data[i] = rng.randfn(0.0, 1.0) * amp
			data[i + 1] = rng.randfn(0.0, 1.0) * amp
	return data.to_byte_array()


func _ensure_ocean() -> bool:
	if not enable_ocean:
		return true
	for pass_name in ["ocean_evolve", "ocean_ifft", "ocean_assemble"]:
		if not _ensure_pipeline(pass_name, pass_name + ".glsl"):
			return false
	var n := clampi(ocean_size, 16, 256)
	if _ocean_built_size == n and _ocean_h0.is_valid():
		return true
	for rid in _ocean_spectra + _ocean_spatial + _ocean_ping:
		_free_rid(rid)
	_ocean_spectra.clear()
	_ocean_spatial.clear()
	_ocean_ping.clear()
	_free_rid(_ocean_h0)
	_free_rid(_ocean_displacement)
	_free_rid(_ocean_normal)
	_ocean_h0 = _make_texture(n, n, RenderingDevice.DATA_FORMAT_R32G32B32A32_SFLOAT,
			_ocean_h0_data(n))
	for i in 3:
		_ocean_spectra.append(_make_texture(n, n,
				RenderingDevice.DATA_FORMAT_R32G32B32A32_SFLOAT))
		_ocean_spatial.append(_make_texture(n, n,
				RenderingDevice.DATA_FORMAT_R32G32B32A32_SFLOAT))
		_ocean_ping.append(_make_texture(n, n,
				RenderingDevice.DATA_FORMAT_R32G32B32A32_SFLOAT))
	_ocean_displacement = _make_texture(n, n,
			RenderingDevice.DATA_FORMAT_R32G32B32A32_SFLOAT)
	_ocean_normal = _make_texture(n, n,
			RenderingDevice.DATA_FORMAT_R32G32B32A32_SFLOAT)
	_ocean_built_size = n
	return _ocean_h0.is_valid() and _ocean_displacement.is_valid()


func _ocean_push(axis: float) -> PackedByteArray:
	return PackedFloat32Array([
		float(_ocean_built_size), ocean_patch_size, _time, ocean_choppiness,
		axis, ocean_wind_speed, ocean_wind_dir.x, ocean_wind_dir.y,
	]).to_byte_array()


func _ocean_steps() -> Array:
	var steps: Array = []
	var n := _ocean_built_size
	var evolve_set := _cached_set("ocean_evolve", [
		_uniform(0, RenderingDevice.UNIFORM_TYPE_TEXTURE, _ocean_h0),
		_uniform(1, RenderingDevice.UNIFORM_TYPE_IMAGE, _ocean_spectra[0]),
		_uniform(2, RenderingDevice.UNIFORM_TYPE_IMAGE, _ocean_spectra[1]),
		_uniform(3, RenderingDevice.UNIFORM_TYPE_IMAGE, _ocean_spectra[2]),
	])
	steps.append(_step("ocean_evolve", evolve_set, _ocean_push(ocean_amplitude),
			_groups(Vector3i(n, n, 1), Vector3i(8, 8, 1)), false))
	for field in 3:
		var row_set := _cached_set("ocean_ifft", [
			_uniform(0, RenderingDevice.UNIFORM_TYPE_TEXTURE, _ocean_spectra[field]),
			_uniform(1, RenderingDevice.UNIFORM_TYPE_IMAGE, _ocean_ping[field]),
		])
		steps.append(_step("ocean_ifft", row_set, _ocean_push(0.0),
				Vector3i(n, 1, 1), true))
		var col_set := _cached_set("ocean_ifft", [
			_uniform(0, RenderingDevice.UNIFORM_TYPE_TEXTURE, _ocean_ping[field]),
			_uniform(1, RenderingDevice.UNIFORM_TYPE_IMAGE, _ocean_spatial[field]),
		])
		steps.append(_step("ocean_ifft", col_set, _ocean_push(1.0),
				Vector3i(n, 1, 1), true))
	var assemble_set := _cached_set("ocean_assemble", [
		_uniform(0, RenderingDevice.UNIFORM_TYPE_TEXTURE, _ocean_spatial[0]),
		_uniform(1, RenderingDevice.UNIFORM_TYPE_TEXTURE, _ocean_spatial[1]),
		_uniform(2, RenderingDevice.UNIFORM_TYPE_TEXTURE, _ocean_spatial[2]),
		_uniform(3, RenderingDevice.UNIFORM_TYPE_IMAGE, _ocean_displacement),
		_uniform(4, RenderingDevice.UNIFORM_TYPE_IMAGE, _ocean_normal),
	])
	steps.append(_step("ocean_assemble", assemble_set, _ocean_push(ocean_amplitude),
			_groups(Vector3i(n, n, 1), Vector3i(8, 8, 1)), true))
	return steps



## Camera uniform buffer shared by cascade-sample / SSGI /
## denoise: (position/near, forward/far, right/tan-half-fov,
## up/aspect), 64 bytes (tork_postfx::ssgi_gpu contract).
func _ensure_camera_ubo(camera: Dictionary) -> bool:
	if not _camera_ubo.is_valid():
		_camera_ubo = _rd.uniform_buffer_create(64)
		if not _camera_ubo.is_valid():
			return false
	var pos: Vector3 = camera["position"]
	var forward: Vector3 = camera["forward"]
	var right: Vector3 = camera["right"]
	var up: Vector3 = camera["up"]
	var data := PackedFloat32Array([
		pos.x, pos.y, pos.z, camera_near,
		forward.x, forward.y, forward.z, camera_far,
		right.x, right.y, right.z, camera["tan_half_fov"],
		up.x, up.y, up.z, camera["aspect"],
	])
	_rd.buffer_update(_camera_ubo, 0, 64, data.to_byte_array())
	return true


func _gi_signature() -> String:
	return "%s|%s|%d|%f|%d|%f|%s|%s|%f|%f|%f|%f|%d|%s" % [
		gi_bounds_min, gi_bounds_max, gi_levels, gi_base_spacing,
		gi_base_octa_res, gi_base_interval, gi_background,
		gi_merge_fix, gi_bounce_strength, gi_hysteresis,
		gi_change_scale, gi_voxel_size, _gi_triangle_count,
		_gi_signed_mode]


func _gi_brick_signature_str() -> String:
	return "%s|%s|%f|%d|%s" % [gi_bounds_min, gi_bounds_max,
			gi_voxel_size, _gi_triangle_count, _gi_signed_mode]


## Build/rebuild the shared sparse SDF brick buffers (triangle
## soup, brick index/list, atlas) when the mesh or brick
## settings changed. Both world GI tiers (cascade, brixel)
## trace these bricks; voxelisation itself is dispatched by
## whichever tier runs first after a rebuild. Returns false
## (caller falls back to the legacy gather) when no mesh is
## registered or caps are exceeded.
func _ensure_gi_bricks() -> bool:
	if _gi_triangle_count == 0:
		return false
	var signature := _gi_brick_signature_str()
	if signature == _gi_brick_signature and not _gi_mesh_dirty \
			and _gi_atlas_buffer.is_valid():
		return true
	var size := gi_bounds_max - gi_bounds_min
	if size.x <= 0.0 or size.y <= 0.0 or size.z <= 0.0 \
			or gi_voxel_size <= 0.0:
		push_error("TorkGpu: invalid world GI brick settings")
		return false
	var brick_world := gi_voxel_size * 8.0
	_gi_brick_dims = Vector3i(
			maxi(int(ceil(size.x / brick_world)), 1),
			maxi(int(ceil(size.y / brick_world)), 1),
			maxi(int(ceil(size.z / brick_world)), 1))
	var total_bricks := _gi_brick_dims.x * _gi_brick_dims.y * _gi_brick_dims.z
	if total_bricks > 65536:
		push_error("TorkGpu: world GI brick grid %d exceeds cap 65536"
				% total_bricks)
		return false
	_gi_narrow_band = brick_world * sqrt(3.0)
	# Candidate bricks: triangle AABBs expanded by the narrow
	# band (conservative; mirrors candidate_bricks in tork_gi).
	var marked: Dictionary = {}
	for t in _gi_triangle_count:
		var lo := Vector3.INF
		var hi := -Vector3.INF
		for corner in 3:
			var base := t * 32 + corner * 4
			var p := Vector3(_gi_mesh_triangles[base],
					_gi_mesh_triangles[base + 1], _gi_mesh_triangles[base + 2])
			lo = lo.min(p)
			hi = hi.max(p)
		lo -= Vector3.ONE * _gi_narrow_band
		hi += Vector3.ONE * _gi_narrow_band
		var start := Vector3i(
				clampi(int(floor((lo.x - gi_bounds_min.x) / brick_world)),
						0, _gi_brick_dims.x - 1),
				clampi(int(floor((lo.y - gi_bounds_min.y) / brick_world)),
						0, _gi_brick_dims.y - 1),
				clampi(int(floor((lo.z - gi_bounds_min.z) / brick_world)),
						0, _gi_brick_dims.z - 1))
		var end := Vector3i(
				clampi(int(floor((hi.x - gi_bounds_min.x) / brick_world)),
						0, _gi_brick_dims.x - 1),
				clampi(int(floor((hi.y - gi_bounds_min.y) / brick_world)),
						0, _gi_brick_dims.y - 1),
				clampi(int(floor((hi.z - gi_bounds_min.z) / brick_world)),
						0, _gi_brick_dims.z - 1))
		for z in range(start.z, end.z + 1):
			for y in range(start.y, end.y + 1):
				for x in range(start.x, end.x + 1):
					marked[Vector3i(x, y, z)] = true
	var coords: Array = marked.keys()
	# Canonical slot order (x, then y, then z): matches
	# tork_gi::pack_brick_grid, so atlas/cache slots agree
	# between CPU and GPU.
	coords.sort_custom(func(a: Vector3i, b: Vector3i) -> bool:
		if a.x != b.x:
			return a.x < b.x
		if a.y != b.y:
			return a.y < b.y
		return a.z < b.z)
	_gi_allocated_bricks = coords.size()
	var brick_index := PackedInt32Array()
	brick_index.resize(total_bricks)
	brick_index.fill(-1)
	var brick_list := PackedInt32Array()
	brick_list.resize(coords.size() * 4)
	for slot in coords.size():
		var coord: Vector3i = coords[slot]
		brick_index[(coord.z * _gi_brick_dims.y + coord.y)
				* _gi_brick_dims.x + coord.x] = slot
		brick_list[slot * 4] = coord.x
		brick_list[slot * 4 + 1] = coord.y
		brick_list[slot * 4 + 2] = coord.z
		brick_list[slot * 4 + 3] = slot
	# (Re)create brick buffers; stale GI uniform sets reference
	# freed RIDs, so drop those cache entries (other passes'
	# sets built earlier this frame must survive).
	for key in _set_cache.keys():
		if key.begins_with("gi_") or key.begins_with("ssgi_"):
			_free_rid(_set_cache[key])
			_set_cache.erase(key)
	for rid in [_gi_tri_buffer, _gi_brick_index_buffer,
			_gi_brick_list_buffer, _gi_atlas_buffer]:
		_free_rid(rid)
	_gi_tri_buffer = _rd.storage_buffer_create(
			_gi_mesh_triangles.size() * 4, _gi_mesh_triangles.to_byte_array())
	_gi_brick_index_buffer = _rd.storage_buffer_create(
			brick_index.size() * 4, brick_index.to_byte_array())
	_gi_brick_list_buffer = _rd.storage_buffer_create(
			maxi(brick_list.size() * 4, 16), brick_list.to_byte_array())
	_gi_atlas_buffer = _rd.storage_buffer_create(
			maxi(coords.size() * 512 * 32, 32))
	if not (_gi_tri_buffer.is_valid() and _gi_atlas_buffer.is_valid()
			and _gi_brick_index_buffer.is_valid()):
		push_error("TorkGpu: world GI brick buffer creation failed")
		return false
	_gi_brick_signature = signature
	_gi_mesh_dirty = false
	_gi_voxelise_pending = true
	_gi_cascade_reset = true
	_brixel_reset = true
	# Tier plans key off the brick set: force their rebuild.
	_gi_plan_signature = ""
	_brixel_signature = ""
	return true


## Build/rebuild cascade GI plan buffers when cascade settings
## changed. Mirrors tork_gi::gpu_layout plan math and caps.
func _ensure_gi_cascade() -> bool:
	if not _ensure_gi_bricks():
		return false
	var size := gi_bounds_max - gi_bounds_min
	if gi_levels < 1 or gi_levels > 6 \
			or gi_base_octa_res < 2 or gi_base_octa_res > 8 \
			or gi_base_spacing <= 0.0 or gi_base_interval <= 0.0:
		push_error("TorkGpu: invalid cascade GI settings")
		return false
	var signature := _gi_signature()
	if signature == _gi_plan_signature and _gi_ray_buffer.is_valid():
		return true
	# Cascade plan (mirrors GpuCascadePlan).
	_gi_plan_levels.clear()
	var probe_offset := 0
	var ray_offset := 0
	for level in gi_levels:
		var spacing := gi_base_spacing * float(1 << level)
		var octa_res := gi_base_octa_res << level
		var dims := Vector3i(
				maxi(int(floor(size.x / spacing)) + 1, 1),
				maxi(int(floor(size.y / spacing)) + 1, 1),
				maxi(int(floor(size.z / spacing)) + 1, 1))
		var probe_count := dims.x * dims.y * dims.z
		var ray_count := probe_count * octa_res * octa_res
		_gi_plan_levels.append({
			"level": level, "dims": dims, "spacing": spacing,
			"octa_res": octa_res,
			"t_min": (float(1 << level) - 1.0) * gi_base_interval,
			"t_max": (float(2 << level) - 1.0) * gi_base_interval,
			"probe_offset": probe_offset, "ray_offset": ray_offset,
			"probe_count": probe_count, "ray_count": ray_count,
		})
		probe_offset += probe_count
		ray_offset += ray_count
	if ray_offset > 4194304 or probe_offset > 1048576:
		push_error("TorkGpu: cascade GI plan %d rays / %d probes over cap"
				% [ray_offset, probe_offset])
		_gi_plan_levels.clear()
		return false
	# Config uniform/storage buffer: 10 vec4 per level.
	var config := PackedFloat32Array()
	for level in gi_levels:
		var plan: Dictionary = _gi_plan_levels[level]
		var upper: Dictionary = _gi_plan_levels[level + 1] \
				if level + 1 < gi_levels else {}
		var dims: Vector3i = plan["dims"]
		var upper_dims: Vector3i = upper.get("dims", Vector3i.ZERO)
		config.append_array(PackedFloat32Array([
			gi_bounds_min.x, gi_bounds_min.y, gi_bounds_min.z, gi_base_spacing,
			gi_background.r, gi_background.g, gi_background.b, gi_base_interval,
			float(dims.x), float(dims.y), float(dims.z), float(level),
			float(plan["octa_res"]), float(plan["probe_offset"]),
			float(plan["ray_offset"]),
			float(upper["ray_offset"]) if not upper.is_empty() else -1.0,
			float(upper_dims.x), float(upper_dims.y), float(upper_dims.z),
			float(upper.get("octa_res", 0)),
			plan["t_min"], plan["t_max"],
			clampf(gi_bounce_strength, 0.0, 1.0), gi_base_spacing * 0.25,
			clampf(gi_hysteresis, 0.0, 0.98),
			1.0 if gi_merge_fix else 0.0, 1.0, 128.0,
			gi_bounds_min.x, gi_bounds_min.y, gi_bounds_min.z, gi_voxel_size,
			float(_gi_brick_dims.x), float(_gi_brick_dims.y),
			float(_gi_brick_dims.z), _gi_narrow_band,
			plan["spacing"],
			upper.get("spacing", plan["spacing"] * 2.0),
			gi_voxel_size * 0.5, gi_change_scale,
		]))
	# (Re)create cascade buffers; drop stale cascade uniform
	# sets (brick sets stay: those RIDs did not change).
	for key in _set_cache.keys():
		if key.begins_with("gi_probe_classify") \
				or key.begins_with("gi_cascade"):
			_free_rid(_set_cache[key])
			_set_cache.erase(key)
	for rid in [_gi_config_buffer, _gi_probe_buffer,
			_gi_ray_buffer, _gi_prev_ray_buffer]:
		_free_rid(rid)
	_gi_config_buffer = _rd.storage_buffer_create(
			config.size() * 4, config.to_byte_array())
	_gi_probe_buffer = _rd.storage_buffer_create(probe_offset * 16)
	_gi_ray_buffer_bytes = ray_offset * 16
	_gi_ray_buffer = _rd.storage_buffer_create(_gi_ray_buffer_bytes)
	_gi_prev_ray_buffer = _rd.storage_buffer_create(_gi_ray_buffer_bytes)
	if not (_gi_config_buffer.is_valid() and _gi_ray_buffer.is_valid()
			and _gi_prev_ray_buffer.is_valid()):
		push_error("TorkGpu: cascade GI buffer creation failed")
		return false
	_gi_plan_signature = signature
	_gi_cascade_reset = true
	return true


## Shared voxelisation dispatch for both world GI tiers.
## Caller must have ensured the gi_voxelise pipeline.
func _gi_voxelise_step() -> Dictionary:
	var voxelise_set := _cached_set("gi_voxelise", [
		_uniform(0, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, _gi_tri_buffer),
		_uniform(1, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_gi_brick_list_buffer),
		_uniform(2, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, _gi_atlas_buffer),
	])
	var push := PackedFloat32Array([
		gi_bounds_min.x, gi_bounds_min.y, gi_bounds_min.z, gi_voxel_size,
		float(_gi_triangle_count), float(_gi_allocated_bricks),
		1.0 if _gi_signed_mode else 0.0, _gi_narrow_band,
	]).to_byte_array()
	_gi_voxelise_pending = false
	return _step("gi_voxelise", voxelise_set, push,
			Vector3i(int(ceil(float(_gi_allocated_bricks * 512) / 64.0)), 1, 1),
			false)


## Cascade GI steps: voxelise (when pending), classify every
## level, cascade top-down, sample to `target`. Barriers between
## dependent dispatches, as the frame graph schedules them.
func _gi_cascade_steps(depth: RID, normal_tex: RID, has_normal: bool,
		target: RID, internal_size: Vector2i) -> Array:
	var steps: Array = []
	for pass_name in ["gi_voxelise", "gi_probe_classify", "gi_cascade",
			"gi_cascade_sample"]:
		if not _ensure_pipeline(pass_name, pass_name + ".glsl"):
			return []
	var barrier := false
	if _gi_voxelise_pending:
		steps.append(_gi_voxelise_step())
		barrier = true
	var classify_set := _cached_set("gi_probe_classify", [
		_uniform(0, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, _gi_config_buffer),
		_uniform(1, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_gi_brick_index_buffer),
		_uniform(2, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, _gi_atlas_buffer),
		_uniform(3, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, _gi_probe_buffer),
	])
	for level in gi_levels:
		var plan: Dictionary = _gi_plan_levels[level]
		var push := PackedFloat32Array([float(level), 0.0, 0.0, 0.0]).to_byte_array()
		steps.append(_step("gi_probe_classify", classify_set, push,
				Vector3i(int(ceil(float(plan["probe_count"]) / 64.0)), 1, 1),
				barrier))
		barrier = true
	var cascade_set := _cached_set("gi_cascade", [
		_uniform(0, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, _gi_config_buffer),
		_uniform(1, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_gi_brick_index_buffer),
		_uniform(2, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, _gi_atlas_buffer),
		_uniform(3, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, _gi_probe_buffer),
		_uniform(4, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, _gi_ray_buffer),
		_uniform(5, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_gi_prev_ray_buffer),
	])
	for level in range(gi_levels - 1, -1, -1):
		var plan: Dictionary = _gi_plan_levels[level]
		var push := PackedFloat32Array([
			float(level), 1.0 if _gi_cascade_reset else 0.0,
			float(_gi_cascade_frame), 0.0,
		]).to_byte_array()
		steps.append(_step("gi_cascade", cascade_set, push,
				Vector3i(int(ceil(float(plan["ray_count"]) / 64.0)), 1, 1),
				barrier))
		barrier = true
	var sample_set := _cached_set("gi_cascade_sample", [
		_uniform(0, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, _gi_config_buffer),
		_uniform(1, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, _gi_probe_buffer),
		_uniform(2, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, _gi_ray_buffer),
		_uniform(3, RenderingDevice.UNIFORM_TYPE_UNIFORM_BUFFER, _camera_ubo),
		_uniform(4, RenderingDevice.UNIFORM_TYPE_TEXTURE, depth),
		_uniform(5, RenderingDevice.UNIFORM_TYPE_TEXTURE, normal_tex),
		_uniform(6, RenderingDevice.UNIFORM_TYPE_IMAGE, target),
	])
	var sample_push := PackedFloat32Array([
		float(internal_size.x), float(internal_size.y),
		float(_gi_size.x), float(_gi_size.y),
		gi_intensity, 1.0 if has_normal else 0.0, 0.0, 0.0,
	]).to_byte_array()
	steps.append(_step("gi_cascade_sample", sample_set, sample_push,
			_groups(Vector3i(_gi_size.x, _gi_size.y, 1), Vector3i(8, 8, 1)),
			barrier))
	_gi_copy_after_frame = true
	_gi_cascade_frame += 1
	return steps


## Build/rebuild brixel GI buffers when the brick set, brixel
## settings or probe grid changed. Mirrors
## tork_gi::brixel_gpu_layout plan math and caps (probe cap
## 32768, probe-ray cap 2097152); returns false (caller falls
## back to the legacy gather) when no mesh is registered or
## caps are exceeded. Cache buffers are zero-filled on rebuild:
## history restarts rather than sampling stale slots.
func _ensure_gi_brixel(internal_size: Vector2i) -> bool:
	if not _ensure_gi_bricks():
		return false
	if brixel_probe_tile < 4 or brixel_probe_tile > 64 \
			or brixel_octa_res < 2 or brixel_octa_res > 16 \
			or brixel_max_distance <= 0.0:
		push_error("TorkGpu: invalid brixel GI settings")
		return false
	var probe_dims := Vector2i(
			int(ceil(float(internal_size.x) / float(brixel_probe_tile))),
			int(ceil(float(internal_size.y) / float(brixel_probe_tile))))
	var probes := probe_dims.x * probe_dims.y
	if probes > 32768 or probes * brixel_octa_res * brixel_octa_res > 2097152:
		push_error("TorkGpu: brixel GI probe grid %d probes over cap" % probes)
		return false
	var signature := "%s|%d|%d|%f|%f|%f|%f|%f|%f|%f|%f|%s|%f|%s|%s" % [
			_gi_brick_signature, brixel_probe_tile, brixel_octa_res,
			brixel_max_distance, brixel_cache_blend, brixel_cache_decay,
			brixel_irradiance_hysteresis, brixel_irradiance_decay,
			brixel_propagate_fill, brixel_propagate_smoothing,
			brixel_specular_strength, gi_background, gi_intensity,
			probe_dims, internal_size]
	if signature == _brixel_signature \
			and _brixel_radiance_cache.is_valid():
		return true
	_brixel_probe_dims = probe_dims
	# Config block: 8 vec4 (tork_gi::BrixelGpuPlan::config_vec4s).
	var config := PackedFloat32Array([
		gi_bounds_min.x, gi_bounds_min.y, gi_bounds_min.z, gi_voxel_size,
		float(_gi_brick_dims.x), float(_gi_brick_dims.y),
		float(_gi_brick_dims.z), _gi_narrow_band,
		gi_background.r, gi_background.g, gi_background.b,
		brixel_max_distance,
		float(brixel_octa_res), float(probe_dims.x),
		float(probe_dims.y), float(brixel_probe_tile),
		clampf(brixel_cache_blend, 0.01, 1.0),
		clampf(brixel_cache_decay, 0.0, 1.0),
		clampf(brixel_irradiance_hysteresis, 0.0, 0.98),
		clampf(brixel_irradiance_decay, 0.0, 1.0),
		clampf(brixel_propagate_fill, 0.0, 1.0),
		clampf(brixel_propagate_smoothing, 0.0, 1.0),
		gi_voxel_size, float(_gi_allocated_bricks),
		float(internal_size.x), float(internal_size.y), 256.0, 256.0,
		gi_voxel_size * 0.5, 128.0,
		clampf(brixel_specular_strength, 0.0, 1.0), gi_intensity,
	])
	for key in _set_cache.keys():
		if key.begins_with("gi_brixel"):
			_free_rid(_set_cache[key])
			_set_cache.erase(key)
	for rid in _brixel_sh_buffers:
		_free_rid(rid)
	_brixel_sh_buffers.clear()
	for rid in [_brixel_config_buffer, _brixel_radiance_cache,
			_brixel_radiance_accum, _brixel_sh_accum,
			_brixel_probe_info, _brixel_probe_rays]:
		_free_rid(rid)
	var bricks := maxi(_gi_allocated_bricks, 1)
	_brixel_config_buffer = _rd.storage_buffer_create(
			config.size() * 4, config.to_byte_array())
	_brixel_radiance_cache = _rd.storage_buffer_create(bricks * 64 * 16)
	_brixel_radiance_accum = _rd.storage_buffer_create(bricks * 64 * 16)
	for i in 2:
		_brixel_sh_buffers.append(
				_rd.storage_buffer_create(bricks * 9 * 16))
	_brixel_sh_index = 0
	_brixel_sh_accum = _rd.storage_buffer_create(bricks * 28 * 4)
	_brixel_probe_info = _rd.storage_buffer_create(probes * 32)
	_brixel_probe_rays = _rd.storage_buffer_create(
			probes * brixel_octa_res * brixel_octa_res * 16)
	if not (_brixel_config_buffer.is_valid()
			and _brixel_radiance_cache.is_valid()
			and _brixel_sh_buffers[0].is_valid()
			and _brixel_sh_buffers[1].is_valid()
			and _brixel_probe_rays.is_valid()):
		push_error("TorkGpu: brixel GI buffer creation failed")
		return false
	_brixel_signature = signature
	_brixel_reset = true
	return true


## Brixel GI steps: voxelise (when pending), inject lit output
## into the radiance cache, update cache, spawn + fill +
## project screen probes, update the SH irradiance cache
## (ping-pong), resolve diffuse+specular to `target`. Barriers
## between dependent dispatches, as the frame graph schedules
## them (tork_gpu GiMode::Brixel).
func _gi_brixel_steps(color: RID, depth: RID, normal_tex: RID,
		has_normal: bool, target: RID,
		internal_size: Vector2i) -> Array:
	var steps: Array = []
	for pass_name in ["gi_voxelise", "gi_brixel_inject",
			"gi_brixel_cache_update", "gi_brixel_probe_spawn",
			"gi_brixel_probe_fill", "gi_brixel_probe_project",
			"gi_brixel_irradiance_update", "gi_brixel_resolve"]:
		if not _ensure_pipeline(pass_name, pass_name + ".glsl"):
			return []
	var push := PackedFloat32Array([
		float(_brixel_frame), 1.0 if _brixel_reset else 0.0,
		1.0 if has_normal else 0.0, 0.0,
	]).to_byte_array()
	var bricks := maxi(_gi_allocated_bricks, 1)
	var probes := _brixel_probe_dims.x * _brixel_probe_dims.y
	var sh_prev := _brixel_sh_buffers[_brixel_sh_index]
	var sh_next := _brixel_sh_buffers[1 - _brixel_sh_index]
	var barrier := false
	if _gi_voxelise_pending:
		steps.append(_gi_voxelise_step())
		barrier = true
	var inject_set := _cached_set("gi_brixel_inject", [
		_uniform(0, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_brixel_config_buffer),
		_uniform(1, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_gi_brick_index_buffer),
		_uniform(2, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_brixel_radiance_accum),
		_uniform(3, RenderingDevice.UNIFORM_TYPE_UNIFORM_BUFFER,
				_camera_ubo),
		_uniform(4, RenderingDevice.UNIFORM_TYPE_TEXTURE, color),
		_uniform(5, RenderingDevice.UNIFORM_TYPE_TEXTURE, depth),
	])
	var inject_tiles := Vector2i(
			int(ceil(float(internal_size.x) / 4.0)),
			int(ceil(float(internal_size.y) / 4.0)))
	steps.append(_step("gi_brixel_inject", inject_set, push,
			_groups(Vector3i(inject_tiles.x, inject_tiles.y, 1),
					Vector3i(8, 8, 1)),
			barrier))
	var cache_update_set := _cached_set("gi_brixel_cache_update", [
		_uniform(0, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_brixel_config_buffer),
		_uniform(1, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_brixel_radiance_cache),
		_uniform(2, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_brixel_radiance_accum),
	])
	steps.append(_step("gi_brixel_cache_update", cache_update_set,
			push,
			Vector3i(int(ceil(float(bricks * 64) / 64.0)), 1, 1),
			true))
	var spawn_set := _cached_set("gi_brixel_probe_spawn", [
		_uniform(0, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_brixel_config_buffer),
		_uniform(1, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_brixel_probe_info),
		_uniform(2, RenderingDevice.UNIFORM_TYPE_UNIFORM_BUFFER,
				_camera_ubo),
		_uniform(3, RenderingDevice.UNIFORM_TYPE_TEXTURE, depth),
		_uniform(4, RenderingDevice.UNIFORM_TYPE_TEXTURE, normal_tex),
	])
	steps.append(_step("gi_brixel_probe_spawn", spawn_set, push,
			Vector3i(int(ceil(float(probes) / 64.0)), 1, 1), false))
	var fill_set := _cached_set("gi_brixel_probe_fill", [
		_uniform(0, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_brixel_config_buffer),
		_uniform(1, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_gi_brick_index_buffer),
		_uniform(2, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_gi_atlas_buffer),
		_uniform(3, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_brixel_radiance_cache),
		_uniform(4, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				sh_prev),
		_uniform(5, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_brixel_probe_info),
		_uniform(6, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_brixel_probe_rays),
	])
	steps.append(_step("gi_brixel_probe_fill", fill_set, push,
			Vector3i(int(ceil(float(
					probes * brixel_octa_res * brixel_octa_res)
					/ 64.0)), 1, 1),
			true))
	var project_set := _cached_set("gi_brixel_probe_project", [
		_uniform(0, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_brixel_config_buffer),
		_uniform(1, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_gi_brick_index_buffer),
		_uniform(2, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_brixel_probe_info),
		_uniform(3, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_brixel_probe_rays),
		_uniform(4, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_brixel_sh_accum),
	])
	steps.append(_step("gi_brixel_probe_project", project_set, push,
			Vector3i(int(ceil(float(probes) / 64.0)), 1, 1), true))
	var irradiance_set := _cached_set("gi_brixel_irradiance_update", [
		_uniform(0, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_brixel_config_buffer),
		_uniform(1, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_gi_brick_index_buffer),
		_uniform(2, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_gi_brick_list_buffer),
		_uniform(3, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				sh_prev),
		_uniform(4, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_brixel_sh_accum),
		_uniform(5, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				sh_next),
	])
	steps.append(_step("gi_brixel_irradiance_update", irradiance_set,
			push, Vector3i(int(ceil(float(bricks) / 64.0)), 1, 1),
			true))
	var resolve_set := _cached_set("gi_brixel_resolve", [
		_uniform(0, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_brixel_config_buffer),
		_uniform(1, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_gi_brick_index_buffer),
		_uniform(2, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_gi_atlas_buffer),
		_uniform(3, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				_brixel_radiance_cache),
		_uniform(4, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				sh_next),
		_uniform(5, RenderingDevice.UNIFORM_TYPE_UNIFORM_BUFFER,
				_camera_ubo),
		_uniform(6, RenderingDevice.UNIFORM_TYPE_TEXTURE, depth),
		_uniform(7, RenderingDevice.UNIFORM_TYPE_TEXTURE, normal_tex),
		_uniform(8, RenderingDevice.UNIFORM_TYPE_IMAGE, target),
	])
	var resolve_push := PackedFloat32Array([
		float(internal_size.x), float(internal_size.y),
		float(_gi_size.x), float(_gi_size.y),
		1.0 if has_normal else 0.0, float(_brixel_frame), 0.0, 0.0,
	]).to_byte_array()
	steps.append(_step("gi_brixel_resolve", resolve_set, resolve_push,
			_groups(Vector3i(_gi_size.x, _gi_size.y, 1),
					Vector3i(8, 8, 1)),
			true))
	# Next frame reads what this frame wrote.
	_brixel_sh_index = 1 - _brixel_sh_index
	_brixel_frame += 1
	_brixel_reset = false
	return steps


## SSGI steps: ray march into the ping-pong raw texture, denoise
## into the GI texture (adding cascade GI when it ran).
func _ssgi_steps(color: RID, depth: RID, normal_tex: RID, has_normal: bool,
		velocity: RID, add_tex: RID, add_strength: float,
		internal_size: Vector2i, barrier_before: bool) -> Array:
	if not _ensure_pipeline("ssgi_raymarch", "ssgi_raymarch.glsl") \
			or not _ensure_pipeline("ssgi_denoise", "ssgi_denoise.glsl"):
		return []
	var history := _ssgi_textures[_ssgi_history_index]
	var raw_out := _ssgi_textures[1 - _ssgi_history_index]
	var velocity_tex := velocity if velocity.is_valid() else color
	var raymarch_set := _cached_set("ssgi_raymarch", [
		_uniform(0, RenderingDevice.UNIFORM_TYPE_TEXTURE, color),
		_uniform(1, RenderingDevice.UNIFORM_TYPE_TEXTURE, depth),
		_uniform(2, RenderingDevice.UNIFORM_TYPE_TEXTURE, normal_tex),
		_uniform(3, RenderingDevice.UNIFORM_TYPE_TEXTURE, history),
		_uniform(4, RenderingDevice.UNIFORM_TYPE_TEXTURE, velocity_tex),
		_uniform(5, RenderingDevice.UNIFORM_TYPE_UNIFORM_BUFFER, _camera_ubo),
		_uniform(6, RenderingDevice.UNIFORM_TYPE_IMAGE, raw_out),
	])
	var temporal := 0.0 if _ssgi_reset else clampf(ssgi_temporal_weight, 0.0, 0.99)
	var push := PackedFloat32Array([
		float(internal_size.x), float(internal_size.y),
		float(_gi_size.x), float(_gi_size.y),
		maxf(ssgi_radius, 0.01), maxf(ssgi_thickness, 0.001),
		maxf(ssgi_intensity, 0.0), temporal,
		float(clampi(ssgi_rays_per_pixel, 1, 64)),
		float(clampi(ssgi_steps_per_ray, 1, 128)),
		float(_ssgi_frame), 1.0 if has_normal else 0.0,
		camera_near, camera_far, maxf(ssgi_velocity_scale, 0.0),
		1.0 if _ssgi_reset else 0.0,
	]).to_byte_array()
	var groups := _groups(Vector3i(_gi_size.x, _gi_size.y, 1), Vector3i(8, 8, 1))
	var steps: Array = []
	steps.append(_step("ssgi_raymarch", raymarch_set, push, groups,
			barrier_before))
	var denoise_set := _cached_set("ssgi_denoise", [
		_uniform(0, RenderingDevice.UNIFORM_TYPE_TEXTURE, raw_out),
		_uniform(1, RenderingDevice.UNIFORM_TYPE_TEXTURE, depth),
		_uniform(2, RenderingDevice.UNIFORM_TYPE_TEXTURE, normal_tex),
		_uniform(3, RenderingDevice.UNIFORM_TYPE_TEXTURE, add_tex),
		_uniform(4, RenderingDevice.UNIFORM_TYPE_UNIFORM_BUFFER, _camera_ubo),
		_uniform(5, RenderingDevice.UNIFORM_TYPE_IMAGE, _gi_texture),
	])
	var denoise_push := PackedFloat32Array([
		float(_gi_size.x), float(_gi_size.y),
		float(internal_size.x), float(internal_size.y),
		float(clampi(ssgi_denoise_radius, 0, 32)), add_strength,
		1.0 if has_normal else 0.0, camera_near, camera_far,
		0.0, 0.0, 0.0,
	]).to_byte_array()
	steps.append(_step("ssgi_denoise", denoise_set, denoise_push, groups, true))
	_ssgi_history_index = 1 - _ssgi_history_index
	_ssgi_frame += 1
	_ssgi_reset = false
	return steps

## Build this frame's pass list in tork_gpu schedule order.
func _build_pass_list(depth: RID, color: RID, velocity: RID,
		normal_tex: RID, has_normal: bool, camera: Dictionary,
		internal_size: Vector2i, dt: float) -> Array:
	var steps: Array = []
	# Low-frequency simulation passes may run at half rate on
	# the mobile tier; dt scales so motion speed is unchanged.
	var sim_due := sim_interval <= 1 or _frame_index % sim_interval == 0
	var sim_dt := dt * float(maxi(sim_interval, 1))
	if sim_due and enable_ocean and _ensure_ocean():
		steps.append_array(_ocean_steps())
	if enable_deform and _ensure_deform() and not _deform_stamps.is_empty():
		var deform_set := _cached_set("deform_stamp", [
			_uniform(0, RenderingDevice.UNIFORM_TYPE_IMAGE, _deform_texture),
		])
		# Dispatch only each stamp's bounding box (clamped to the
		# field), not the whole field per stamp; stamps past the
		# per-frame cap stay queued for the next frame. Barrier
		# between stamps: they read-modify-write the same image.
		var dispatch_count := mini(_deform_stamps.size(),
				MAX_DEFORM_STAMPS_PER_FRAME)
		var dispatched := 0
		for i in dispatch_count:
			var s: Vector4 = _deform_stamps[i]
			var bbox_min := Vector2i(
					clampi(int(floor(s.x - s.z)), 0, deform_size),
					clampi(int(floor(s.y - s.z)), 0, deform_size))
			var bbox_max := Vector2i(
					clampi(int(ceil(s.x + s.z)) + 1, 0, deform_size),
					clampi(int(ceil(s.y + s.z)) + 1, 0, deform_size))
			var bbox_size := bbox_max - bbox_min
			if bbox_size.x <= 0 or bbox_size.y <= 0:
				continue # stamp entirely outside the field
			var push := PackedFloat32Array([
				s.x, s.y, s.z, s.z, s.w,
				_deform_stamp_darkens[i], deform_max_depth, 0.0,
				float(bbox_min.x), float(bbox_min.y),
			]).to_byte_array()
			steps.append(_step("deform_stamp", deform_set, push,
					_groups(Vector3i(bbox_size.x, bbox_size.y, 1), Vector3i(8, 8, 1)),
					dispatched > 0))
			dispatched += 1
		_deform_stamps = _deform_stamps.slice(dispatch_count)
		_deform_stamp_darkens = _deform_stamp_darkens.slice(dispatch_count)
	if enable_hiz and _ensure_hiz(depth, internal_size):
		for level in _hiz_textures.size():
			var src_size := internal_size if level == 0 else _hiz_sizes[level - 1]
			var dst_size := _hiz_sizes[level]
			# Level 0 converts Godot reverse-Z depth to the tork_hiz
			# convention; later levels read the pyramid as-is.
			var push := PackedFloat32Array([
				float(src_size.x), float(src_size.y),
				float(dst_size.x), float(dst_size.y),
				1.0 if level == 0 else 0.0, 0.0,
			]).to_byte_array()
			steps.append(_step("hiz_downsample", _hiz_uniform_sets[level], push,
					_groups(Vector3i(dst_size.x, dst_size.y, 1), Vector3i(8, 8, 1)),
					level > 0))
	if sim_due and enable_foliage:
		var cells := foliage_grid.x * foliage_grid.y
		var push := PackedFloat32Array([
			sim_dt, float(cells), float(foliage_grid.x),
			foliage_origin.x, foliage_origin.y, foliage_cell_size,
			foliage_spring_k, foliage_damping,
			float(mini(interactors.size(), 8)), foliage_max_displacement,
		]).to_byte_array()
		steps.append(_step("foliage_bend", _foliage_uniform_set, push,
				_groups(Vector3i(cells, 1, 1), Vector3i(64, 1, 1)), false))
	if sim_due and enable_particles:
		var collider_count := _upload_particle_params(sim_dt)
		# Push constants: bend-grid geometry + collider count
		# (descriptor::pack_push_constants); the rest of the
		# step parameters ride the 208-byte uniform block.
		var push := PackedFloat32Array([
			float(foliage_grid.x), float(foliage_grid.y),
			foliage_origin.x, foliage_origin.y, foliage_cell_size,
			float(collider_count),
		]).to_byte_array()
		# Reads the bend buffer foliage_bend just wrote: barrier,
		# as the frame graph schedules it.
		steps.append(_step("particle_integrate", _particle_uniform_set, push,
				_groups(Vector3i(particle_count, 1, 1), Vector3i(64, 1, 1)),
				sim_due and enable_foliage))
	var atmo_built := false
	if enable_atmosphere:
		var lut_steps := _atmosphere_steps()
		atmo_built = not lut_steps.is_empty()
		steps.append_array(lut_steps)
	if (enable_gi or enable_postfx or enable_upscale_fsr or enable_fsr_sdk
			or (enable_atmosphere and atmosphere_composite)
			or enable_mlab) \
			and color.is_valid() and _ensure_screen_textures(internal_size):
		var screen_groups := _groups(
				Vector3i(internal_size.x, internal_size.y, 1), Vector3i(8, 8, 1))
		var gi_ran := false
		if sim_due and enable_gi:
			var world_ran := false
			var ssgi_ran := false
			if (enable_gi_cascade or enable_gi_brixel or enable_ssgi) \
					and _ensure_camera_ubo(camera):
				var normal_or_dummy := normal_tex if has_normal else color
				# One world tier per frame: brixel takes
				# precedence over cascade when both are set.
				if enable_gi_brixel and _ensure_gi_brixel(internal_size):
					var target := _cascade_gi_texture if enable_ssgi \
							else _gi_texture
					var brixel_steps := _gi_brixel_steps(color, depth,
							normal_or_dummy, has_normal, target,
							internal_size)
					if not brixel_steps.is_empty():
						steps.append_array(brixel_steps)
						world_ran = true
				elif enable_gi_brixel:
					push_error("TorkGpu: brixel GI unavailable "
							+ "(no mesh or over caps); legacy gather")
				elif enable_gi_cascade and _ensure_gi_cascade():
					var target := _cascade_gi_texture if enable_ssgi \
							else _gi_texture
					var cascade_steps := _gi_cascade_steps(depth,
							normal_or_dummy, has_normal, target,
							internal_size)
					if not cascade_steps.is_empty():
						steps.append_array(cascade_steps)
						world_ran = true
				elif enable_gi_cascade:
					push_error("TorkGpu: cascade GI unavailable "
							+ "(no mesh or over caps); legacy gather")
				if enable_ssgi and _ssgi_textures.size() == 2:
					var add_tex := _cascade_gi_texture if world_ran \
							else color
					var ssgi_steps := _ssgi_steps(color, depth,
							normal_or_dummy, has_normal, velocity,
							add_tex, 1.0 if world_ran else 0.0,
							internal_size, world_ran)
					if not ssgi_steps.is_empty():
						steps.append_array(ssgi_steps)
						ssgi_ran = true
			if not world_ran and not ssgi_ran \
					and _ensure_pipeline("gi_update", "gi_update.glsl"):
				var gi_set := _cached_set("gi_update", [
					_uniform(0, RenderingDevice.UNIFORM_TYPE_TEXTURE, color),
					_uniform(1, RenderingDevice.UNIFORM_TYPE_TEXTURE, depth),
					_uniform(2, RenderingDevice.UNIFORM_TYPE_IMAGE, _gi_texture),
				])
				var gi_push := PackedFloat32Array([
					float(internal_size.x), float(internal_size.y),
					float(_gi_size.x), float(_gi_size.y),
					gi_intensity, gi_radius_px, 0.05, 0.0,
				]).to_byte_array()
				steps.append(_step("gi_update", gi_set, gi_push,
						_groups(Vector3i(_gi_size.x, _gi_size.y, 1),
								Vector3i(8, 8, 1)),
						false))
				gi_ran = true
			gi_ran = gi_ran or world_ran or ssgi_ran
		# Frame compositing order: GI reads the opaque colour,
		# atmosphere applies aerial/sky over it, MLAB resolves
		# registered transparents over that, then postfx/FSR
		# sharpen/upscale the composited frame.
		var composited := false
		if enable_atmosphere and atmosphere_composite \
				and depth.is_valid():
			var atmo_steps := _atmosphere_frame_steps(color,
					depth, camera, internal_size,
					gi_ran or atmo_built)
			composited = not atmo_steps.is_empty()
			steps.append_array(atmo_steps)
		if enable_mlab:
			var mlab_steps := _mlab_steps(color, internal_size,
					gi_ran or composited)
			composited = composited or not mlab_steps.is_empty()
			steps.append_array(mlab_steps)
		var blit := _blit_variant(color)
		if enable_postfx and enable_gi \
				and _ensure_pipeline("postfx", "postfx.glsl") \
				and _ensure_pipeline(blit[0], blit[1]):
			var postfx_set := _cached_set("postfx", [
				_uniform(0, RenderingDevice.UNIFORM_TYPE_TEXTURE, color),
				_uniform(1, RenderingDevice.UNIFORM_TYPE_TEXTURE, _gi_texture),
				_uniform(2, RenderingDevice.UNIFORM_TYPE_TEXTURE, depth),
				_uniform(3, RenderingDevice.UNIFORM_TYPE_IMAGE, _postfx_work),
			])
			var postfx_push := PackedFloat32Array([
				float(internal_size.x), float(internal_size.y),
				postfx_gi_strength, postfx_sharpness,
				postfx_contact_strength, 0.0, 0.0, 0.0,
			]).to_byte_array()
			steps.append(_step("postfx", postfx_set, postfx_push,
					screen_groups, gi_ran or composited))
			var blit_set := _cached_set(blit[0], [
				_uniform(0, RenderingDevice.UNIFORM_TYPE_TEXTURE, _postfx_work),
				_uniform(1, RenderingDevice.UNIFORM_TYPE_IMAGE, color),
			])
			steps.append(_step(blit[0], blit_set, PackedByteArray(),
					screen_groups, true))
		if enable_upscale_fsr and not _fsr_sdk_active() \
				and velocity.is_valid() \
				and _ensure_pipeline("upscale_fsr", "upscale_fsr.glsl") \
				and _ensure_pipeline(blit[0], blit[1]):
			var fsr_set := _cached_set("upscale_fsr", [
				_uniform(0, RenderingDevice.UNIFORM_TYPE_TEXTURE, color),
				_uniform(1, RenderingDevice.UNIFORM_TYPE_TEXTURE, depth),
				_uniform(2, RenderingDevice.UNIFORM_TYPE_TEXTURE, velocity),
				_uniform(3, RenderingDevice.UNIFORM_TYPE_IMAGE, _fsr_sharpened),
				_uniform(4, RenderingDevice.UNIFORM_TYPE_IMAGE, _fsr_reactive),
			])
			var fsr_push := PackedFloat32Array([
				float(internal_size.x), float(internal_size.y),
				float(internal_size.x), float(internal_size.y),
				fsr_sharpness, 1.0, 1.0, 1.0,  # sharp, reactive, mv scale xy
				camera_near, camera_far, 2.0, 0.0,
			]).to_byte_array()
			steps.append(_step("upscale_fsr", fsr_set, fsr_push,
					screen_groups, enable_postfx))
			var fsr_blit_set := _cached_set(blit[0], [
				_uniform(0, RenderingDevice.UNIFORM_TYPE_TEXTURE, _fsr_sharpened),
				_uniform(1, RenderingDevice.UNIFORM_TYPE_IMAGE, color),
			])
			steps.append(_step(blit[0], fsr_blit_set, PackedByteArray(),
					screen_groups, true))
	return steps


func _upload_interactors() -> void:
	if not _interactor_buffer.is_valid():
		return
	if interactors == _last_interactors:
		return # unchanged: skip the per-frame buffer upload
	_last_interactors = interactors.duplicate()
	var data := PackedFloat32Array()
	data.resize(8 * 4)
	for i in mini(interactors.size(), 8):
		var item := interactors[i]
		data[i * 4 + 0] = item.x
		data[i * 4 + 1] = item.y
		data[i * 4 + 2] = item.z
		data[i * 4 + 3] = item.w
	_rd.buffer_update(_interactor_buffer, 0, data.size() * 4, data.to_byte_array())


## FSR SDK path is usable only with the branded binary
## (patch 0002) and the TorkFsrUpscaler extension present,
## and until a dispatch fails (then the shader pass takes
## over from the next frame).
func _fsr_sdk_active() -> bool:
	if not enable_fsr_sdk:
		_fsr_fallback_reason = "disabled"
		return false
	if _fsr_sdk_failed:
		_fsr_fallback_reason = "dispatch_failed"
		return false
	if _rd == null:
		_fsr_fallback_reason = "no_vulkan_device"
		return false
	# Mobile gate (tork_upscale::dispatch_gate): Android/other
	# mobile run the phone-verified shader pass unless the
	# project explicitly opted in to the SDK dispatch there.
	if (OS.has_feature("android") or OS.has_feature("mobile")) \
			and not fsr_sdk_mobile_opt_in:
		_fsr_fallback_reason = "mobile_without_opt_in"
		_log_fsr_fallback_once()
		return false
	if not _rd.has_method("driver_callback_add_callable"):
		_fsr_fallback_reason = "unpatched_binary"
		_log_fsr_fallback_once()
		return false
	if not ClassDB.class_exists("TorkFsrUpscaler"):
		_fsr_fallback_reason = "extension_missing"
		_log_fsr_fallback_once()
		return false
	_fsr_fallback_reason = ""
	return true


func _log_fsr_fallback_once() -> void:
	if _fsr_fallback_logged == _fsr_fallback_reason:
		return
	_fsr_fallback_logged = _fsr_fallback_reason
	push_warning("TorkGpu: FSR SDK dispatch not active (%s); "
			% _fsr_fallback_reason
			+ "shader upscale pass runs instead")


## FSR state for debug overlays / device verification runs:
## which path is live, how many SDK dispatches recorded, and
## why the shader pass is running when it is.
func get_fsr_stats() -> Dictionary:
	return {
		"sdk_requested": enable_fsr_sdk,
		"sdk_active": _fsr_sdk_active(),
		"sdk_dispatches": _fsr_sdk_dispatches,
		"sdk_failed": _fsr_sdk_failed,
		"mobile_opt_in": fsr_sdk_mobile_opt_in,
		"jitter_applied": fsr_sdk_jitter_applied,
		"fallback_reason": _fsr_fallback_reason,
		"platform_mobile": OS.has_feature("android")
				or OS.has_feature("mobile"),
	}


func _halton(index: int, base: int) -> float:
	var result := 0.0
	var fraction := 1.0
	var i := index
	while i > 0:
		fraction /= float(base)
		result += fraction * float(i % base)
		i /= base
	return result


# Patch-0002 API is called dynamically so this script still
# parses on an unpatched binary (gpu-shaders CI parse check
# uses the official Godot build). Enum values are the
# RenderingDevice.DriverResource / CallbackResourceUsage
# ordinals from the patched headers.
const DRIVER_RESOURCE_LOGICAL_DEVICE := 0
const DRIVER_RESOURCE_PHYSICAL_DEVICE := 1
const DRIVER_RESOURCE_TEXTURE := 6
const DRIVER_RESOURCE_TEXTURE_DATA_FORMAT := 8
const CALLBACK_USAGE_TEXTURE_SAMPLE := 13
const CALLBACK_USAGE_STORAGE_IMAGE_READ_WRITE := 15


func _native_handle(rid: RID) -> int:
	return _rd.call("get_driver_resource",
			DRIVER_RESOURCE_TEXTURE, rid, 0)


func _native_format(rid: RID) -> int:
	return _rd.call("get_driver_resource",
			DRIVER_RESOURCE_TEXTURE_DATA_FORMAT, rid, 0)


func _on_fsr_sdk_callback(command_buffer: int) -> void:
	_fsr_sdk_params["command_buffer"] = command_buffer
	var err: int = _fsr_sdk.dispatch(_fsr_sdk_params)
	if err == 0:
		_fsr_sdk_dispatches += 1
	if err != 0:
		_fsr_sdk_failed = true
		push_error("TorkGpu: FSR SDK dispatch failed (%d); " % err
				+ "falling back to the shader pass")


func _queue_fsr_sdk(color: RID, depth: RID, velocity: RID,
		internal_size: Vector2i, dt: float) -> void:
	if _fsr_sdk == null:
		_fsr_sdk = ClassDB.instantiate("TorkFsrUpscaler")
	if _fsr_sdk_size != internal_size:
		_fsr_sdk.destroy()
		var err: int = _fsr_sdk.create(
				_rd.call("get_driver_resource",
						DRIVER_RESOURCE_LOGICAL_DEVICE, RID(), 0),
				_rd.call("get_driver_resource",
						DRIVER_RESOURCE_PHYSICAL_DEVICE, RID(), 0),
				internal_size.x, internal_size.y,
				true, fsr_sdk_debug, true)
		if err != 0:
			_fsr_sdk_failed = true
			push_error("TorkGpu: FSR SDK context create failed (%d)" % err)
			return
		_fsr_sdk_size = internal_size
		_fsr_sdk_frame = 0
	if not _ensure_pipeline("upscale_blit", "upscale_blit.glsl"):
		return

	_fsr_sdk_frame += 1
	_fsr_sdk_params = {
		"color": _native_handle(color),
		"color_format": _native_format(color),
		"depth": _native_handle(depth),
		"depth_format": _native_format(depth),
		"motion": _native_handle(velocity),
		"motion_format": _native_format(velocity),
		"dilated_depth": _native_handle(_fsr_dilated_depth),
		"dilated_depth_format": _native_format(_fsr_dilated_depth),
		"dilated_motion": _native_handle(_fsr_dilated_motion),
		"dilated_motion_format": _native_format(_fsr_dilated_motion),
		"reconstructed_depth": _native_handle(_fsr_reconstructed_depth),
		"reconstructed_depth_format": _native_format(
				_fsr_reconstructed_depth),
		"output": _native_handle(_fsr_sharpened),
		"output_format": _native_format(_fsr_sharpened),
		"render_width": internal_size.x,
		"render_height": internal_size.y,
		"output_width": internal_size.x,
		"output_height": internal_size.y,
		# Zero unless the projection really used the offset
		# (fsr_sdk_jitter_applied); see the export's comment.
		"jitter_x": (_halton(_fsr_sdk_frame, 2) - 0.5)
				if fsr_sdk_jitter_applied else 0.0,
		"jitter_y": (_halton(_fsr_sdk_frame, 3) - 0.5)
				if fsr_sdk_jitter_applied else 0.0,
		"sharpness": fsr_sharpness,
		"frame_time_ms": dt * 1000.0,
		"reset": _fsr_sdk_frame == 1,
		"camera_near": camera_near,
		"camera_far": camera_far,
		"camera_fov_degrees": 75.0,
	}
	# Graph usages match the SDK states: inputs sampled
	# (SHADER_READ_ONLY_OPTIMAL), shared/output storage
	# read-write (GENERAL).
	var resources: Array = []
	for rid in [color, depth, velocity]:
		resources.append({"rid": rid,
				"usage": CALLBACK_USAGE_TEXTURE_SAMPLE})
	for rid in [_fsr_dilated_depth, _fsr_dilated_motion,
			_fsr_reconstructed_depth, _fsr_sharpened]:
		resources.append({"rid": rid,
				"usage": CALLBACK_USAGE_STORAGE_IMAGE_READ_WRITE})
	var err: int = _rd.call("driver_callback_add_callable",
			Callable(self, "_on_fsr_sdk_callback"), resources)
	if err != OK:
		_fsr_sdk_failed = true
		push_error("TorkGpu: driver_callback_add_callable failed (%d)" % err)
		return

	var blit := _blit_variant(color)
	if not _ensure_pipeline(blit[0], blit[1]):
		return
	var blit_set := _cached_set(blit[0], [
		_uniform(0, RenderingDevice.UNIFORM_TYPE_TEXTURE, _fsr_sharpened),
		_uniform(1, RenderingDevice.UNIFORM_TYPE_IMAGE, color),
	])
	var compute_list := _rd.compute_list_begin()
	_rd.compute_list_add_barrier(compute_list)
	_rd.compute_list_bind_compute_pipeline(
			compute_list, _pipelines[blit[0]])
	_rd.compute_list_bind_uniform_set(compute_list, blit_set, 0)
	var groups := _groups(
			Vector3i(internal_size.x, internal_size.y, 1), Vector3i(8, 8, 1))
	_rd.compute_list_dispatch(compute_list, groups.x, groups.y, groups.z)
	_rd.compute_list_end()


## Camera basis + pinhole parameters from RenderSceneData for the
## GI/SSGI reconstruction shaders. tan(half-fov) is derived from
## the projection (m11 = 1/tan), so no fov export can drift from
## the actual camera.
func _camera_state(render_data: RenderData,
		internal_size: Vector2i) -> Dictionary:
	var scene_data := render_data.get_render_scene_data()
	var cam_transform := scene_data.get_cam_transform()
	var basis := cam_transform.basis.orthonormalized()
	var projection := scene_data.get_cam_projection()
	var tan_half := 0.7673 # tan(37.5 deg), Godot default fov 75
	if absf(projection.y.y) > 1e-6:
		tan_half = 1.0 / absf(projection.y.y)
	return {
		"transform": cam_transform,
		"projection": projection,
		"position": cam_transform.origin,
		"forward": -basis.z,
		"right": basis.x,
		"up": basis.y,
		"tan_half_fov": tan_half,
		"aspect": float(internal_size.x) / float(maxi(internal_size.y, 1)),
	}


## Execute the pass list. Normally one compute list, barriers
## exactly where the frame graph put barrier steps. When
## measuring GI cost, the list splits at the GI segment so
## timestamp markers bracket exactly the GI passes (markers
## cannot sit inside a compute list); step order and barrier
## placement are otherwise unchanged.
func _execute_steps(steps: Array) -> void:
	var index := 0
	while index < steps.size():
		var gi_segment: bool = measure_gi_cost and \
				GiCost.is_gi_pass(String(steps[index]["name"]))
		var end := index
		while end < steps.size():
			var step_gi: bool = measure_gi_cost and \
					GiCost.is_gi_pass(String(steps[end]["name"]))
			if step_gi != gi_segment:
				break
			end += 1
		if gi_segment:
			_rd.capture_timestamp("tork_gi_begin")
		var compute_list := _rd.compute_list_begin()
		for i in range(index, end):
			var step: Dictionary = steps[i]
			if not step["uniform_set"].is_valid():
				push_error("TorkGpu: pass %s has invalid uniform set"
						% step["name"])
				continue
			if step["barrier_before"]:
				_rd.compute_list_add_barrier(compute_list)
			_rd.compute_list_bind_compute_pipeline(
					compute_list, step["pipeline"])
			_rd.compute_list_bind_uniform_set(
					compute_list, step["uniform_set"], 0)
			var push: PackedByteArray = step["push"]
			if not push.is_empty():
				_rd.compute_list_set_push_constant(
						compute_list, push, push.size())
			var groups: Vector3i = step["groups"]
			_rd.compute_list_dispatch(
					compute_list, groups.x, groups.y, groups.z)
		_rd.compute_list_end()
		if gi_segment:
			_rd.capture_timestamp("tork_gi_end")
			_gi_cost_pending_modes.append(current_gi_mode_name())
			# Bound the queue if timestamps never publish
			# (device without timestamp support): count the
			# loss instead of growing or misaligning modes.
			while _gi_cost_pending_modes.size() > 8:
				_gi_cost_pending_modes.pop_front()
				_gi_cost_missed += 1
		index = end


func _render_callback(callback_type: int, render_data: RenderData) -> void:
	if callback_type != EFFECT_CALLBACK_TYPE_POST_OPAQUE:
		return
	_rd = RenderingServer.get_rendering_device()
	if _rd == null:
		return # Compatibility renderer: no RenderingDevice, no passes.
	var buffers := render_data.get_render_scene_buffers() as RenderSceneBuffersRD
	if buffers == null:
		return
	var internal_size := buffers.get_internal_size()
	if internal_size.x == 0 or internal_size.y == 0:
		return
	var depth := buffers.get_depth_texture()
	var color := buffers.get_color_texture()
	var velocity := buffers.get_velocity_texture()
	_refresh_buffer_needs()
	var normal_tex := RID()
	var has_normal := false
	if gi_use_normal_texture and (enable_gi_cascade \
			or enable_gi_brixel or enable_ssgi) \
			and buffers.has_texture("forward_clustered", "normal_roughness"):
		normal_tex = buffers.get_texture("forward_clustered",
				"normal_roughness")
		has_normal = normal_tex.is_valid()
	var camera := _camera_state(render_data, internal_size)
	if enable_hiz and not depth.is_valid():
		return
	if not _ensure_simulation_buffers():
		return

	var now := Time.get_ticks_msec()
	var dt := 1.0 / 60.0
	if _last_ticks_msec > 0:
		dt = clampf(float(now - _last_ticks_msec) / 1000.0, 1.0 / 240.0, 1.0 / 20.0)
	_last_ticks_msec = now
	_time += dt
	_frame_index += 1

	_upload_interactors()
	var steps := _build_pass_list(depth, color, velocity, normal_tex,
			has_normal, camera, internal_size, dt)
	if measure_gi_cost:
		_harvest_gi_cost()
		_gi_cost_internal_size = internal_size
	if not steps.is_empty():
		_execute_steps(steps)
	# GPU instancing cull against this frame's pyramid; the
	# compacted indirect buffer feeds the indirect draw below
	# (same submission: compute writes are ordered before the
	# draw list that reads them).
	if enable_instancing and enable_hiz \
			and not _hiz_textures.is_empty():
		_ensure_instancing()
		if _instancing != null and _instancing.instance_count() > 0:
			_instancing.set_hiz_levels(_hiz_textures, _hiz_sizes)
			var vp: PackedFloat32Array = _instancing.view_projection(
					camera["transform"], camera["projection"])
			_instancing.cull(vp, internal_size,
					instancing_bias, instancing_mode)
			if enable_indirect_draw and color.is_valid() \
					and depth.is_valid():
				_draw_indirect(vp, color, depth)
	# Cascade history: current rays become next frame's bounce /
	# hysteresis source.
	if _gi_copy_after_frame and _gi_ray_buffer.is_valid() \
			and _gi_prev_ray_buffer.is_valid():
		_rd.buffer_copy(_gi_ray_buffer, _gi_prev_ray_buffer, 0, 0,
				_gi_ray_buffer_bytes)
		_gi_copy_after_frame = false
		_gi_cascade_reset = false

	# FSR 3.1 SDK dispatch, recorded into the graph's command
	# buffer by the driver callback (patches/0002), then blit
	# back to color. Recording order is graph order.
	if _fsr_sdk_active() and color.is_valid() and depth.is_valid() \
			and velocity.is_valid() \
			and _ensure_screen_textures(internal_size):
		_queue_fsr_sdk(color, depth, velocity, internal_size, dt)


## BufferedVRAM upload + indirect draw into the scene target.
## Fence completion uses the bounded-latency model (at most
## `slots` frames in flight): note_presented runs once per
## callback before planning, so a slot is only overwritten
## after the ring has fully rotated past its frame. A
## slot-busy refusal skips this frame's draw and is counted,
## never silently overwritten.
func _draw_indirect(vp: PackedFloat32Array, color: RID,
		depth: RID) -> void:
	_ensure_vram()
	_ensure_indirect_draw()
	if _vram == null or _indirect_draw == null or _vram.is_empty():
		return
	_vram.note_presented()
	var plan: Dictionary = _vram.upload(vram_upload_budget)
	if plan.has("error"):
		if plan["error"] == "slot_busy":
			_indirect_draw_stats["slot_busy_skips"] += 1
		return
	_indirect_draw_stats["last_upload_bytes"] = \
			int(plan["upload_bytes"])
	if _indirect_draw.draw_to_scene(_instancing,
			_vram.current_buffer(), _vram.buffer_generation(),
			vp, color, depth):
		_indirect_draw_stats["draws"] += 1
		_indirect_draw_stats["last_commands"] = \
				_instancing.last_draw_count()
