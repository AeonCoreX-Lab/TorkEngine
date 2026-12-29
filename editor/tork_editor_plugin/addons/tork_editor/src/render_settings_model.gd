@tool
extends RefCounted
## Schema-driven editor settings for the newer engine modules:
## GI tier + measured cost (tork_gi / tork_postfx SSGI /
## tork_gpu GiMode + gi_cost), far-impostor LOD submission
## (tork_crowdvat far_impostor + impostor_submit), Hillaire
## atmosphere + frame compositing and MLAB OIT
## (tork_postfx::atmosphere / ::mlab), foliage
## bending/fire/regrowth/growth (tork_foliage), FSR/XeSS
## upscaling (tork_upscale), GPU instancing + BufferedVRAM
## indirect draw (tork_hiz / tork_vram), FluidSynth SoundFont
## (tork_soundfont, compile-time opt-in, LGPL) and
## accessibility (tork_access). Field names, defaults and
## ranges mirror the Rust structs named in each section help.
##
## The dock renders controls from SCHEMA, so desktop and the
## Android editor get the same panel from the same table.
## Values persist two ways: ProjectSettings keys
## (tork/render/..., tork/accessibility/...) and the
## res://tork_render_settings.json interchange document.
## Honest scope: no Rust loader reads that JSON yet; the
## settings record the project choice with the same validation
## rules the Rust side enforces, so a future loader is
## mechanical and invalid combinations (XeSS without opt-in,
## FSR SDK on mobile without acknowledgement, SoundFont
## without the LGPL opt-in note) are refused here first.

const SECTIONS: Array = [
    ["gi", "Global illumination",
        "tork_gi cascades/Brixelizer + tork_postfx SSGI; "
        + "tier names mirror tork_gpu GiMode. Cascade/Brixelizer "
        + "are compile-time modules: selecting one records the "
        + "choice, the build must include the backend."],
    ["far_lod", "Far impostors (LOD submission)",
        "tork_crowdvat far_impostor + impostor_submit: "
        + "screen-space-error cut between full mesh, cluster "
        + "LOD, octahedral impostor and culled, submitted as "
        + "per-atlas instanced billboards. Threshold defaults "
        + "mirror the vegetation profile; presets retune them."],
    ["atmosphere", "Atmosphere (Hillaire)",
        "tork_postfx::atmosphere Earth defaults; budget tier "
        + "uses smaller LUTs for phones, full uses the paper's "
        + "sizes. LUTs rebuild on sun/parameter change; frame "
        + "compositing applies aerial perspective + sky over "
        + "the opaque frame (linear-depth conversion pass)."],
    ["mlab", "Transparency (MLAB OIT)",
        "tork_postfx::mlab moment-based order-independent "
        + "transparency over registered fragments. Optional "
        + "tier, off by default: sorted alpha is the baseline, "
        + "and the same transparents must not draw both ways. "
        + "Moments+accum cost 36 bytes/pixel."],
    ["foliage", "Foliage",
        "tork_foliage bending field, fire CA, regrowth and "
        + "cook-time flora growth (L-system / space colonization)."],
    ["upscale", "Upscaling (FSR / XeSS)",
        "tork_upscale: FSR 3.1 is the default path, the shader "
        + "pass is the phone-verified mobile default, the SDK "
        + "dispatch on mobile needs explicit opt-in, and XeSS "
        + "is opt-in only, never a default (queued backend)."],
    ["instancing", "GPU instancing & BufferedVRAM",
        "tork_hiz frustum + Hi-Z cull with deterministic "
        + "indirect compaction, drawn by "
        + "gpu/tork_indirect_draw_rd.gd; per-instance records "
        + "upload through the BufferedVRAM consumer "
        + "(gpu/tork_vram_rd.gd, dirty ranges only). Runtime "
        + "toggles on the harness, no rebuild."],
    ["soundfont", "SoundFont (FluidSynth)",
        "tork_soundfont: LGPL-2.1-or-later, compile-time opt-in "
        + "only, dynamically linked, never a default and never "
        + "part of the MIT core. Enabling needs a rebuild with "
        + "the fluidsynth-ffi feature plus LGPL notices."],
    ["accessibility", "Accessibility & locale",
        "tork_access subtitles, colour-vision correction, "
        + "game-speed assist and locale (Bangla/Arabic are "
        + "first-class; shaping itself is the text stack's job)."],
]

# Field: [key, section, label, type, default, min, max, step,
#         options, help]
# type: enum | bool | float | int | string
const SCHEMA: Array = [
    ["gi.tier", "gi", "GI tier", "enum", "screen_space", 0, 0, 0,
        ["off", "screen_space", "ssgi", "cascade", "brixel",
            "cascade_ssgi", "brixel_ssgi"],
        "GiMode: screen-space gather is the cheap default; "
        + "cascade = Radiance Cascades, brixel = Brixelizer "
        + "two-level cache, *_ssgi adds SSGI detail."],
    ["gi.quality", "gi", "GI quality preset", "enum", "medium",
        0, 0, 0, ["low", "medium", "high", "ultra"],
        "Scalability ladder (tork_scalability QualityTier); "
        + "the preset buttons also retune the fields below."],
    ["gi.cost_source", "gi", "GI cost source", "enum",
        "planning_estimate", 0, 0, 0,
        ["planning_estimate", "measured", "calibrated"],
        "planning_estimate = tork_gpu planning model; "
        + "measured/calibrated use the recorded tork_gi_cost "
        + "table below (harness GI_COST_JSON). Lavapipe/CPU "
        + "tables never calibrate a shipping budget."],
    ["gi.budget_ms", "gi", "GI budget (ms, 0 = none)",
        "float", 2.0, 0.0, 16.67, 0.1, [],
        "GI-segment budget for tier selection and the runtime "
        + "switcher (GiTierRequest/GiSwitcherConfig)."],
    ["gi.measured_min_samples", "gi",
        "Measured min samples / mode", "int", 15, 1, 600, 1,
        [], "Modes under this floor do not calibrate; the "
        + "planning estimate stands, labelled as such."],
    ["gi.measured_table", "gi", "Measured cost table (JSON)",
        "string", "", 0, 0, 0, [],
        "Paste a tork_gi_cost document (GI_COST_JSON line "
        + "from the GPU harness). Provenance and adapter "
        + "travel with the numbers."],
    ["gi.hysteresis", "gi", "Temporal hysteresis", "float", 0.9,
        0.0, 0.98, 0.01, [],
        "History weight (TemporalSettings); 0 = no smoothing."],
    ["gi.change_scale", "gi", "Adaptive change scale", "float",
        1.0, 0.0, 10.0, 0.1, [],
        "<= 0 disables adaptive hysteresis decay."],
    ["gi.cascade_levels", "gi", "Cascade levels", "int", 4,
        1, 6, 1, [], "FrameConfig clamps cascade levels to 1..6."],
    ["gi.base_spacing", "gi", "Cascade probe spacing (m)",
        "float", 0.5, 0.05, 8.0, 0.05, [],
        "Level-0 probe spacing; doubles per level."],
    ["gi.base_octa_res", "gi", "Cascade octa res", "int", 4,
        2, 32, 1, [], "Rays per probe = res^2 at level 0."],
    ["gi.base_interval", "gi", "Cascade base interval (m)",
        "float", 0.5, 0.05, 16.0, 0.05, [],
        "Level-0 traced interval length; doubles per level."],
    ["gi.bounce_strength", "gi", "Bounce strength", "float", 1.0,
        0.0, 1.0, 0.05, [], "0 disables multi-bounce feedback."],
    ["gi.merge_mode", "gi", "Cascade merge mode", "enum", "plain",
        0, 0, 0, ["plain", "trilinear_fix"],
        "Trilinear fix = slanted traces to upper probes."],
    ["gi.ssgi_radius", "gi", "SSGI radius (m)", "float", 2.0,
        0.1, 32.0, 0.1, [], "SsgiParams gather radius."],
    ["gi.ssgi_rays", "gi", "SSGI rays / pixel", "int", 4,
        1, 64, 1, [], "Cap 64 (MAX_RAYS_PER_PIXEL)."],
    ["gi.ssgi_steps", "gi", "SSGI steps / ray", "int", 16,
        1, 128, 1, [], "Cap 128 (MAX_STEPS_PER_RAY)."],
    ["gi.ssgi_thickness", "gi", "SSGI hit thickness (m)", "float",
        0.2, 0.01, 4.0, 0.01, [], "Depth hit window."],
    ["gi.ssgi_intensity", "gi", "SSGI intensity", "float", 1.0,
        0.0, 4.0, 0.05, [], "Bounce intensity multiplier."],
    ["gi.ssgi_temporal", "gi", "SSGI temporal weight", "float",
        0.9, 0.0, 0.99, 0.01, [],
        "History kept per frame; must stay below 1."],
    ["gi.ssgi_denoise_px", "gi", "SSGI denoise radius (px)",
        "int", 4, 0, 32, 1, [], "0 disables the denoise pass."],
    ["gi.ssgi_half_res", "gi", "SSGI half resolution", "bool",
        true, 0, 0, 0, [], "Trace at half res, upsample."],
    ["gi.brixel_octa_res", "gi", "Brixel probe octa res", "int",
        8, 2, 16, 1, [],
        "8 = 64 rays, the documented screen-probe layout."],
    ["gi.brixel_probe_tile", "gi", "Brixel probe tile (px)",
        "int", 16, 4, 64, 1, [], "One screen probe per tile."],
    ["gi.cache_blend", "gi", "Radiance cache blend", "float",
        0.5, 0.01, 1.0, 0.01, [], "Injection blend per frame."],
    ["gi.cache_decay", "gi", "Radiance cache decay", "float",
        0.98, 0.0, 1.0, 0.005, [], "Validity decay per frame."],
    ["gi.irradiance_hysteresis", "gi", "Irradiance hysteresis",
        "float", 0.85, 0.0, 0.98, 0.01, [],
        "SH irradiance-cache history weight."],
    ["gi.propagate_fill", "gi", "SH propagate fill", "float",
        0.5, 0.0, 1.0, 0.05, [],
        "Fill strength for low-validity bricks."],

    ["far_lod.enabled", "far_lod", "Far impostors enabled",
        "bool", true, 0, 0, 0, [],
        "Off keeps full/cluster representations at all ranges."],
    ["far_lod.kind", "far_lod", "Default object kind", "enum",
        "vegetation", 0, 0, 0,
        ["terrain", "prop", "vegetation", "crowd"],
        "Threshold profile (FarObjectKind defaults); "
        + "per-object overrides win at runtime."],
    ["far_lod.max_error_px", "far_lod",
        "Max screen error (px)", "float", 2.5, 0.05, 16.0,
        0.05, [], "Cheaper representation must project under "
        + "this error to be selected."],
    ["far_lod.cull_below_px", "far_lod",
        "Cull below diameter (px)", "float", 2.0, 0.0, 32.0,
        0.1, [], "Projected diameter under this is culled."],
    ["far_lod.min_impostor_distance_m", "far_lod",
        "Min impostor distance (m)", "float", 35.0, 0.0,
        1000.0, 1.0, [], "Impostors never engage closer "
        + "(parallax breakdown)."],
    ["far_lod.hysteresis_ratio", "far_lod",
        "Hysteresis ratio", "float", 0.25, 0.0, 0.9, 0.01,
        [], "Dead band around the error threshold; stops "
        + "boundary popping, drives crossfade."],
    ["far_lod.atlas_cols", "far_lod", "Atlas columns", "int",
        8, 1, 32, 1, [], "Octahedral view grid columns."],
    ["far_lod.atlas_rows", "far_lod", "Atlas rows", "int",
        8, 1, 32, 1, [], "Octahedral view grid rows."],
    ["far_lod.tile_size", "far_lod", "Atlas tile size (px)",
        "int", 128, 8, 1024, 8, [],
        "Texels per view tile edge; atlas must fit 8192."],
    ["far_lod.alpha_threshold", "far_lod",
        "Alpha cutout threshold", "float", 0.5, 0.01, 1.0,
        0.01, [], "Coverage cutout in the billboard shader."],
    ["far_lod.max_instances", "far_lod",
        "Max impostor instances", "int", 65536, 0, 1048576,
        1024, [], "Hard submission cap; smallest on screen "
        + "drop first and are reported."],
    ["far_lod.crossfade", "far_lod", "Stochastic crossfade",
        "bool", true, 0, 0, 0, [],
        "Hash-discard blend across the hysteresis band."],
    ["atmosphere.enabled", "atmosphere", "Atmosphere enabled",
        "bool", true, 0, 0, 0, [], "Hillaire sky + aerial perspective."],
    ["atmosphere.quality", "atmosphere", "LUT quality", "enum",
        "budget", 0, 0, 0, ["budget", "full"],
        "Budget: 128x32 transmittance, 96x48 sky-view, 16 steps. "
        + "Full: 256x64, 200x100, 32 steps."],
    ["atmosphere.sun_elevation_deg", "atmosphere",
        "Sun elevation (deg)", "float", 35.0, -90.0, 90.0, 1.0,
        [], "Below the horizon the sky is physically dark."],
    ["atmosphere.sun_azimuth_deg", "atmosphere",
        "Sun azimuth (deg)", "float", 30.0, -180.0, 180.0, 1.0,
        [], ""],
    ["atmosphere.sun_intensity", "atmosphere", "Sun intensity",
        "float", 10.0, 0.0, 40.0, 0.5, [],
        "HDR radiance scale; tone mapping is the renderer's."],
    ["atmosphere.mie_g", "atmosphere", "Mie asymmetry g",
        "float", 0.8, -0.99, 0.99, 0.01, [],
        "Henyey-Greenstein phase, in (-1, 1)."],
    ["atmosphere.mie_scattering", "atmosphere",
        "Mie scattering (/km)", "float", 0.003996, 0.0, 0.05,
        0.000001, [], "Haze amount at sea level."],
    ["atmosphere.rayleigh_scale_height_km", "atmosphere",
        "Rayleigh scale height (km)", "float", 8.0, 0.5, 30.0,
        0.5, [], "Earth default 8 km."],
    ["atmosphere.ozone_center_km", "atmosphere",
        "Ozone centre (km)", "float", 25.0, 0.0, 60.0, 1.0,
        [], "Ozone tent peak altitude."],
    ["atmosphere.ground_albedo", "atmosphere", "Ground albedo",
        "float", 0.3, 0.0, 1.0, 0.05, [],
        "Flat-albedo ground sphere in the LUT bake."],
    ["atmosphere.composite", "atmosphere",
        "Frame compositing", "bool", true, 0, 0, 0, [],
        "Aerial perspective + sky + sun disc over the frame; "
        + "off = LUTs only for sky materials."],
    ["atmosphere.apply_steps", "atmosphere",
        "Aerial march steps", "int", 16, 1, 64, 1, [],
        "Tier budget: mobile 8, balanced 12, desktop 16."],

    ["mlab.enabled", "mlab", "MLAB OIT enabled", "bool",
        false, 0, 0, 0, [],
        "Optional tier; sorted alpha stays the baseline."],
    ["mlab.near", "mlab", "Depth warp near (m)", "float",
        0.1, 0.001, 100.0, 0.01, [],
        "Log-warp range for absorbance moments."],
    ["mlab.far", "mlab", "Depth warp far (m)", "float",
        1000.0, 1.0, 100000.0, 10.0, [],
        "Must exceed mlab.near."],
    ["mlab.overestimation", "mlab", "Overestimation bias",
        "float", 0.0, 0.0, 1.0, 0.05, [],
        "Trades light leaks against darkening (paper beta)."],
    ["mlab.max_fragments", "mlab", "Fragment cap", "int",
        262144, 1024, 4194304, 1024, [],
        "Tier budget: mobile 65536, balanced 262144, "
        + "desktop 1048576; excess is reported, not dropped."],

    ["foliage.bending_enabled", "foliage", "Bending field",
        "bool", true, 0, 0, 0, [],
        "Interactors stamp displacement the grass shader reads."],
    ["foliage.recovery_tau", "foliage", "Bend recovery tau (s)",
        "float", 1.2, 0.05, 10.0, 0.1, [],
        "Seconds to recover to ~37% of a full bend."],
    ["foliage.interactor_radius", "foliage",
        "Interactor radius (m)", "float", 1.0, 0.05, 8.0, 0.05,
        [], "Default player/creature influence radius."],
    ["foliage.interactor_strength", "foliage",
        "Interactor strength (m)", "float", 0.35, 0.0, 2.0,
        0.05, [], "Peak blade displacement."],
    ["foliage.fire_enabled", "foliage", "Fire propagation",
        "bool", true, 0, 0, 0, [], "Grid CA fire + regrowth."],
    ["foliage.fire_spread_rate", "foliage", "Fire spread rate",
        "float", 0.55, 0.0, 1.0, 0.05, [],
        "Base ignition probability per neighbour per tick."],
    ["foliage.fire_burn_rate", "foliage", "Fire burn rate",
        "float", 0.08, 0.0, 1.0, 0.01, [],
        "Fuel consumed per tick at intensity 1."],
    ["foliage.wind_strength", "foliage", "Wind strength",
        "float", 0.5, 0.0, 1.0, 0.05, [],
        "Wind alignment bias for fire spread."],
    ["foliage.regrowth_rate", "foliage", "Regrowth rate",
        "float", 0.02, 0.0, 0.5, 0.005, [],
        "Logistic health recovery per tick."],
    ["foliage.ambient_moisture", "foliage", "Ambient moisture",
        "float", 0.2, 0.0, 1.0, 0.05, [],
        "Moisture relaxes toward this; wet cells resist fire."],
    ["foliage.growth_generator", "foliage", "Flora generator",
        "enum", "space_colonization", 0, 0, 0,
        ["l_system", "space_colonization"],
        "Cook-time tree growth; runtime cost is mesh+instances."],
    ["foliage.growth_seed", "foliage", "Growth seed", "int", 1,
        0, 999999, 1, [], "Same seed, same tree, every machine."],
    ["foliage.attraction_points", "foliage",
        "Colonization attraction points", "int", 1200, 10,
        20000, 10, [], "Crown-envelope attraction points."],
    ["foliage.pipe_exponent", "foliage", "Pipe-model exponent",
        "float", 2.5, 2.0, 3.0, 0.1, [],
        "r^n = sum of child r^n, n in [2, 3]."],
    ["foliage.leaf_scale", "foliage", "Leaf scale", "float",
        0.35, 0.01, 3.0, 0.05, [], "Leaf instance scale."],

    ["upscale.platform", "upscale", "Target platform", "enum",
        "desktop", 0, 0, 0,
        ["desktop", "console", "android", "other_mobile"],
        "Policy class (tork_upscale::policy); the dock seeds "
        + "this from the editor's own platform."],
    ["upscale.path", "upscale", "Upscale path", "enum", "auto",
        0, 0, 0,
        ["auto", "fsr_sdk_temporal", "shader_upscale_pass",
            "xess_opt_in", "none"],
        "Auto = SDK temporal on desktop/console, shader pass "
        + "on mobile. XeSS is opt-in only, never a default."],
    ["upscale.quality_mode", "upscale", "FSR quality mode",
        "enum", "quality", 0, 0, 0,
        ["native_aa", "quality", "balanced", "performance",
            "ultra_performance"],
        "AMD factors: 1.0x / 1.5x / 1.7x / 2.0x / 3.0x."],
    ["upscale.sdk_mobile_opt_in", "upscale",
        "SDK dispatch on mobile (opt-in)", "bool", false,
        0, 0, 0, [],
        "Acknowledges the SDK temporal path on a phone; "
        + "without it mobile stays on the shader pass."],
    ["upscale.xess_opt_in", "upscale", "XeSS opt-in", "bool",
        false, 0, 0, 0, [],
        "Required before the XeSS path can be selected; the "
        + "backend is queued, never a default or fallback."],
    ["upscale.sharpness", "upscale", "RCAS sharpness", "float",
        0.2, 0.0, 1.0, 0.05, [], "0 disables sharpening."],
    ["upscale.reactive_mask_scale", "upscale",
        "Reactive mask scale", "float", 1.0, 0.0, 1.0, 0.05,
        [], "Particles/transparencies suppress accumulation."],
    ["upscale.drs_enabled", "upscale",
        "Dynamic resolution (DRS)", "bool", false, 0, 0, 0, [],
        "Adapt render scale to hold the frame-time budget."],
    ["upscale.drs_target_fps", "upscale", "DRS target FPS",
        "int", 60, 15, 240, 1, [], "Frame-time budget = 1000/FPS ms."],
    ["upscale.drs_min_scale", "upscale", "DRS min render scale",
        "float", 0.333, 0.1, 1.0, 0.001, [],
        "Lowest scale DRS may reach (default 1/3)."],

    ["soundfont.enabled", "soundfont",
        "SoundFont synthesis (opt-in)", "bool", false, 0, 0, 0,
        [], "Compile-time fluidsynth-ffi feature; off = the "
        + "pure-Rust MIDI scheduler only, no native library."],
    ["soundfont.path", "soundfont", "SoundFont file (.sf2)",
        "string", "", 0, 0, 0, [],
        "Project-relative .sf2 path; licence of the bank is "
        + "the project's responsibility."],
    ["soundfont.sample_rate", "soundfont", "Sample rate (Hz)",
        "int", 48000, 8000, 192000, 1000, [],
        "FluidSynth synth.sample-rate."],
    ["soundfont.gain", "soundfont", "Gain", "float", 0.8,
        0.0, 2.0, 0.05, [], "Output gain before the mix bus."],
    ["soundfont.polyphony", "soundfont", "Polyphony (voices)",
        "int", 256, 1, 4096, 1, [], "Maximum simultaneous voices."],

    ["instancing.enabled", "instancing", "GPU instancing cull",
        "bool", false, 0, 0, 0, [],
        "Harness enable_instancing; instances registered with "
        + "register_instances()."],
    ["instancing.mode", "instancing", "Cull mode", "enum",
        "frustum_hiz", 0, 0, 0,
        ["off", "frustum_only", "frustum_hiz"],
        "Harness instancing_mode 0/1/2; Hi-Z tests last frame's "
        + "pyramid with a conservative bias."],
    ["instancing.bias", "instancing", "Hi-Z depth bias",
        "float", 0.0, 0.0, 0.1, 0.001, [],
        "Conservative occlusion bias (tork_hiz CullParams)."],
    ["instancing.indirect_draw", "instancing",
        "Indirect demo draw", "bool", false, 0, 0, 0, [],
        "Harness enable_indirect_draw: one "
        + "draw_list_draw_indirect into the scene colour/depth; "
        + "needs the cull on and draw records registered."],
    ["instancing.vram_buffering", "instancing",
        "BufferedVRAM buffering", "enum", "triple", 0, 0, 0,
        ["double", "triple"],
        "Slot ring size (tork_vram Buffering); triple buys one "
        + "extra frame of fence slack at 1.5x record VRAM."],
    ["instancing.vram_upload_budget_kb", "instancing",
        "VRAM upload budget (KiB/frame, -1 = all)", "int",
        -1, -1, 65536, 16, [],
        "Harness vram_upload_budget; deferred dirty ranges "
        + "upload on the slot's next turn, never torn."],
    ["accessibility.locale", "accessibility", "Locale", "enum",
        "bn_BD", 0, 0, 0, ["bn_BD", "bn", "en", "ar", "ar_EG"],
        "Lookup falls back bn_BD -> bn -> default -> key."],
    ["accessibility.subtitles_enabled", "accessibility",
        "Subtitles enabled", "bool", true, 0, 0, 0, [], ""],
    ["accessibility.subtitle_font_scale", "accessibility",
        "Subtitle font scale", "float", 1.0, 0.5, 3.0, 0.1,
        [], "Large-print preset uses 1.6."],
    ["accessibility.subtitle_bg_opacity", "accessibility",
        "Subtitle background opacity", "float", 0.6, 0.0, 1.0,
        0.05, [], "0 = no background box."],
    ["accessibility.subtitle_max_lines", "accessibility",
        "Subtitle max lines", "int", 2, 1, 4, 1, [], ""],
    ["accessibility.speaker_labels", "accessibility",
        "Speaker labels", "bool", true, 0, 0, 0, [],
        "Prefix lines with the speaker name."],
    ["accessibility.sound_cues", "accessibility",
        "SDH sound cues", "bool", false, 0, 0, 0, [],
        "[door creaks] alongside dialogue."],
    ["accessibility.subtitle_position", "accessibility",
        "Subtitle position", "enum", "bottom", 0, 0, 0,
        ["bottom", "top"], ""],
    ["accessibility.reading_cps", "accessibility",
        "Reading speed (chars/s)", "float", 17.0, 5.0, 40.0,
        1.0, [], "Drives minimum subtitle display time."],
    ["accessibility.colorblind_kind", "accessibility",
        "Colour-vision correction", "enum", "none", 0, 0, 0,
        ["none", "protanopia", "deuteranopia", "tritanopia"],
        "Daltonization in linear RGB; pair with shape/icon "
        + "redundancy, correction alone is not a guarantee."],
    ["accessibility.colorblind_strength", "accessibility",
        "Correction strength", "float", 1.0, 0.0, 1.0, 0.05,
        [], "Blend of the daltonization shift."],
    ["accessibility.game_speed_preset", "accessibility",
        "Game-speed preset", "enum", "normal", 0, 0, 0,
        ["quarter", "half", "three_quarter", "normal", "fast"],
        "Speed assist scale 0.25 / 0.5 / 0.75 / 1.0 / 1.5."],
    ["accessibility.game_speed_enabled", "accessibility",
        "Game-speed assist enabled", "bool", true, 0, 0, 0, [],
        "Off forces scale 1.0."],
]

const FSR_FACTORS := {
    "native_aa": 1.0, "quality": 1.5, "balanced": 1.7,
    "performance": 2.0, "ultra_performance": 3.0,
}
const SPEED_SCALES := {
    "quarter": 0.25, "half": 0.5, "three_quarter": 0.75,
    "normal": 1.0, "fast": 1.5,
}


static func field(key: String) -> Array:
    for entry in SCHEMA:
        if entry[0] == key:
            return entry
    return []


static func defaults() -> Dictionary:
    var out := {}
    for entry in SCHEMA:
        out[entry[0]] = entry[4]
    return out


## Coerce/clamp an arbitrary dictionary onto the schema.
## Returns {settings, dropped: [unknown keys],
## corrected: [keys whose value was clamped/coerced]}.
static func sanitise(input: Dictionary) -> Dictionary:
    var settings := defaults()
    var dropped: Array = []
    var corrected: Array = []
    for key in input:
        if field(String(key)).is_empty():
            dropped.append(String(key))
    for entry in SCHEMA:
        var key: String = entry[0]
        if not input.has(key):
            continue
        var raw: Variant = input[key]
        var value: Variant = raw
        match String(entry[3]):
            "bool":
                value = bool(raw)
            "int":
                value = clampi(int(raw), int(entry[5]),
                    int(entry[6]))
            "float":
                value = clampf(float(raw), float(entry[5]),
                    float(entry[6]))
                if not is_finite(value):
                    value = float(entry[4])
            "enum":
                value = String(raw)
                if not (entry[8] as Array).has(value):
                    value = String(entry[4])
            "string":
                value = String(raw).strip_edges()
        if value != raw:
            corrected.append(key)
        settings[key] = value
    return {"settings": settings, "dropped": dropped,
        "corrected": corrected}


## Cross-field rules the Rust side enforces, checked here so
## the editor refuses the combination before a build does.
## Returns {ok, errors: [...], warnings: [...]}.
static func validate(settings: Dictionary) -> Dictionary:
    var s: Dictionary = sanitise(settings)["settings"]
    var errors: Array[String] = []
    var warnings: Array[String] = []
    var tier := String(s["gi.tier"])
    if tier in ["cascade", "cascade_ssgi"]:
        warnings.append("Radiance Cascades is a compile-time "
            + "module (locked in Tork Modules); the build must "
            + "include it or GI falls back at runtime.")
    if tier in ["brixel", "brixel_ssgi"]:
        warnings.append("Brixelizer GI is a compile-time module "
            + "(locked in Tork Modules); the build must include "
            + "it and register scene meshes for voxelisation.")
    if String(s["upscale.path"]) == "xess_opt_in" \
            and not bool(s["upscale.xess_opt_in"]):
        errors.append("XeSS path selected without the XeSS "
            + "opt-in tick: XeSS is opt-in only, never a default.")
    if String(s["upscale.path"]) == "xess_opt_in":
        warnings.append("XeSS backend is queued in the registry; "
            + "the selection is recorded, FSR runs until it lands.")
    var platform := String(s["upscale.platform"])
    var mobile := platform in ["android", "other_mobile"]
    if String(s["upscale.path"]) == "fsr_sdk_temporal" \
            and mobile and not bool(s["upscale.sdk_mobile_opt_in"]):
        errors.append("FSR SDK temporal dispatch on mobile "
            + "needs the explicit opt-in tick; the phone-verified "
            + "shader pass is the mobile default.")
    if float(s["upscale.drs_min_scale"]) > 1.0:
        errors.append("DRS min scale must be <= 1.")
    if bool(s["soundfont.enabled"]):
        warnings.append("SoundFont on: build with the "
            + "fluidsynth-ffi feature (dynamic link only), ship "
            + "the LGPL notices and keep the library replaceable.")
        var path := String(s["soundfont.path"])
        if not path.is_empty() \
                and not path.to_lower().ends_with(".sf2"):
            errors.append("SoundFont path must name a .sf2 file.")
        if path.is_empty():
            warnings.append("No .sf2 chosen yet; synthesis "
                + "stays silent until a bank is loaded.")
    if bool(s["instancing.indirect_draw"]) \
            and not bool(s["instancing.enabled"]):
        errors.append("Indirect draw needs the GPU instancing "
            + "cull on: it draws the compacted command buffer "
            + "the cull produces.")
    if bool(s["instancing.enabled"]) \
            and String(s["instancing.mode"]) == "off":
        warnings.append("Instancing cull on with mode off: "
            + "every registered instance is submitted, "
            + "including disabled-flag handling only.")
    if float(s["atmosphere.mie_g"]) <= -1.0 \
            or float(s["atmosphere.mie_g"]) >= 1.0:
        errors.append("Mie g must lie in (-1, 1).")
    var atlas_w := int(s["far_lod.atlas_cols"]) \
            * int(s["far_lod.tile_size"])
    var atlas_h := int(s["far_lod.atlas_rows"]) \
            * int(s["far_lod.tile_size"])
    if atlas_w > 8192 or atlas_h > 8192:
        errors.append("Impostor atlas %dx%d exceeds the 8192 "
                % [atlas_w, atlas_h]
                + "texture cap; shrink grid or tile size.")
    var cost_source := String(s["gi.cost_source"])
    var table_text := String(s["gi.measured_table"]).strip_edges()
    if cost_source != "planning_estimate" \
            and table_text.is_empty():
        warnings.append("GI cost source is %s but no measured "
                % cost_source
                + "table is recorded; selection falls back to "
                + "the planning estimate, labelled as such.")
    if not table_text.is_empty():
        var table: Dictionary = parse_measured_table(table_text)
        if not bool(table["ok"]):
            errors.append("Measured GI cost table: "
                    + String(table["error"]))
        else:
            var provenance := String(table["provenance"])
            if provenance in ["lavapipe_ci", "cpu_reference"]:
                warnings.append("Measured table provenance is "
                        + provenance + " (adapter "
                        + String(table["adapter"]) + "): it "
                        + "proves the measurement path and must "
                        + "not calibrate a shipping budget.")
            var thin: Array = []
            for mode in table["modes"]:
                if int(table["modes"][mode].get(
                        "samples", 0)) < int(
                        s["gi.measured_min_samples"]):
                    thin.append(String(mode))
            if not thin.is_empty():
                warnings.append("Measured modes under the "
                        + "sample floor do not calibrate: "
                        + ", ".join(thin) + ".")
    if float(s["mlab.far"]) <= float(s["mlab.near"]):
        errors.append("MLAB depth warp far must exceed near "
            + "(MlabParams::validate).")
    if bool(s["mlab.enabled"]) and mobile:
        warnings.append("MLAB on a mobile target: moments+"
            + "accum cost 36 bytes/pixel and four dispatches; "
            + "keep the fragment cap at the mobile tier "
            + "(65536) and measure on device before shipping.")
    if bool(s["atmosphere.enabled"]) \
            and not bool(s["atmosphere.composite"]):
        warnings.append("Atmosphere compositing off: LUTs "
            + "build for sky materials, but aerial perspective "
            + "and the sky/sun disc do not composite over the "
            + "frame.")
    return {"ok": errors.is_empty(), "errors": errors,
        "warnings": warnings}


## Parse a recorded tork_gi_cost document (bare JSON or the
## harness GI_COST_JSON log line). Returns {ok, error,
## provenance, adapter, modes}. Mirrors the Rust parser's
## validation: kind tag, known provenance, usable modes.
static func parse_measured_table(text: String) -> Dictionary:
    var document := text.strip_edges()
    if document.begins_with("GI_COST_JSON "):
        document = document.substr(13).strip_edges()
    var parsed: Variant = JSON.parse_string(document)
    if typeof(parsed) != TYPE_DICTIONARY:
        return {"ok": false,
            "error": "not a JSON object"}
    if String(parsed.get("kind", "")) != "tork_gi_cost":
        return {"ok": false,
            "error": "kind is not tork_gi_cost"}
    var provenance := String(parsed.get("provenance", ""))
    if not provenance in ["planning_estimate", "lavapipe_ci",
            "real_gpu", "cpu_reference"]:
        return {"ok": false,
            "error": "unknown provenance " + provenance}
    var modes: Variant = parsed.get("modes", {})
    if typeof(modes) != TYPE_DICTIONARY or modes.is_empty():
        return {"ok": false, "error": "no measured modes"}
    for mode in modes:
        var summary: Variant = modes[mode]
        if typeof(summary) != TYPE_DICTIONARY \
                or not summary.has("median_ms") \
                or int(summary.get("samples", 0)) <= 0:
            return {"ok": false,
                "error": "mode %s has no usable summary" % mode}
    return {"ok": true, "error": "",
        "provenance": provenance,
        "adapter": String(parsed.get("adapter", "")),
        "modes": modes}


## Planning-estimate GI cost per mode at 1080p, mirroring
## tork_gpu::estimate_gi_cost at the default scene (1024
## bricks, 4096 triangles). Planning numbers only; the
## measured table supersedes them when recorded.
static func gi_planning_ms() -> Dictionary:
    var gather := 1.0
    var ssgi := 1.4
    var voxelise := 0.15 + 4096.0 / 262144.0
    var cascade := voxelise + 0.9 + 1024.0 / 4096.0 + 0.35
    var brixel := voxelise + 0.7 + 1024.0 / 3072.0 + 0.55
    return {
        "screen_space": gather * 0.35,
        "ssgi": ssgi * 0.35,
        "cascade": cascade * 0.35,
        "brixel": brixel * 0.35,
        "cascade_ssgi": (cascade + ssgi) * 0.35,
        "brixel_ssgi": (brixel + ssgi) * 0.35,
    }


## Derived numbers the dock shows next to the controls, so a
## choice's cost is visible before saving.
static func derived(settings: Dictionary) -> Dictionary:
    var s: Dictionary = sanitise(settings)["settings"]
    var factor := float(FSR_FACTORS[String(
        s["upscale.quality_mode"])])
    var render_scale := 1.0 / factor
    var platform := String(s["upscale.platform"])
    var mobile := platform in ["android", "other_mobile"]
    var path := String(s["upscale.path"])
    var effective_path := path
    if path == "auto":
        effective_path = "shader_upscale_pass" if mobile \
            else "fsr_sdk_temporal"
    var atmo_full := String(s["atmosphere.quality"]) == "full"
    var planning := gi_planning_ms()
    var table := parse_measured_table(
            String(s["gi.measured_table"])) \
            if not String(s["gi.measured_table"]) \
                    .strip_edges().is_empty() \
            else {"ok": false, "modes": {}}
    var atlas_w := int(s["far_lod.atlas_cols"]) \
            * int(s["far_lod.tile_size"])
    var atlas_h := int(s["far_lod.atlas_rows"]) \
            * int(s["far_lod.tile_size"])
    var temporal := float(s["gi.ssgi_temporal"])
    return {
        "fsr_factor": factor,
        "render_scale": render_scale,
        "pixel_fraction": render_scale * render_scale,
        "render_size_1080p": Vector2i(
            maxi(int(round(1920.0 * render_scale)), 1),
            maxi(int(round(1080.0 * render_scale)), 1)),
        "render_size_phone": Vector2i(
            maxi(int(round(1080.0 * render_scale)), 1),
            maxi(int(round(2400.0 * render_scale)), 1)),
        "effective_upscale_path": effective_path,
        "atmosphere_luts": "256x64 / 32x32 / 200x100, 32 steps" \
            if atmo_full else "128x32 / 16x16 / 96x48, 16 steps",
        "atmosphere_composite": "aerial+sky, %d march steps" \
            % int(s["atmosphere.apply_steps"]) \
            if bool(s["atmosphere.composite"]) else "LUT only",
        "mlab_buffer_mb_1080p": 1920.0 * 1080.0 * 36.0 \
            / 1048576.0,
        "mlab_fragment_cap": int(s["mlab.max_fragments"]),
        "ssgi_history_frames": 1.0 / maxf(1.0 - temporal, 0.01),
        "ssgi_trace_1080p": Vector2i(960, 540) \
            if bool(s["gi.ssgi_half_res"]) else Vector2i(1920, 1080),
        "game_speed_scale": float(SPEED_SCALES[String(
            s["accessibility.game_speed_preset"])]) \
            if bool(s["accessibility.game_speed_enabled"]) else 1.0,
        "drs_budget_ms": 1000.0 / float(s["upscale.drs_target_fps"]),
        "gi_planning_ms": planning,
        "gi_selected_planning_ms": float(planning.get(
                String(s["gi.tier"]), 0.0)),
        "gi_measured_modes": (table["modes"] as Dictionary) \
                .size() if bool(table["ok"]) else 0,
        "gi_measured_provenance": String(
                table.get("provenance", "none")),
        "far_atlas_size": Vector2i(atlas_w, atlas_h),
        # Albedo+normal RGBA8 + depth R16 = 10 bytes/texel,
        # uncompressed contract figure (ImpostorChannels).
        "far_atlas_mb": float(atlas_w * atlas_h * 10)
                / 1048576.0,
        "far_instance_cap_kb": float(
                int(s["far_lod.max_instances"]) * 64) / 1024.0,
    }


## One-tap quality ladder mirroring tork_scalability tiers:
## retunes GI/SSGI/FSR/atmosphere/foliage together, monotone
## in cost. Returns a new sanitised settings dictionary.
static func apply_quality_preset(settings: Dictionary,
        preset: String) -> Dictionary:
    var s: Dictionary = sanitise(settings)["settings"]
    match preset:
        "low":
            s["gi.quality"] = "low"
            s["gi.tier"] = "screen_space"
            s["gi.ssgi_half_res"] = true
            s["gi.ssgi_rays"] = 2
            s["gi.ssgi_steps"] = 8
            s["atmosphere.quality"] = "budget"
            s["atmosphere.apply_steps"] = 8
            s["mlab.enabled"] = false
            s["mlab.max_fragments"] = 65536
            s["upscale.quality_mode"] = "performance"
            s["foliage.attraction_points"] = 600
            s["gi.budget_ms"] = 1.0
            s["far_lod.max_error_px"] = 3.5
            s["far_lod.min_impostor_distance_m"] = 25.0
            s["far_lod.tile_size"] = 64
            s["far_lod.max_instances"] = 16384
        "medium":
            s["gi.quality"] = "medium"
            s["gi.tier"] = "ssgi"
            s["gi.ssgi_half_res"] = true
            s["gi.ssgi_rays"] = 4
            s["gi.ssgi_steps"] = 16
            s["atmosphere.quality"] = "budget"
            s["atmosphere.apply_steps"] = 12
            s["mlab.max_fragments"] = 262144
            s["upscale.quality_mode"] = "balanced"
            s["foliage.attraction_points"] = 1200
            s["gi.budget_ms"] = 2.0
            s["far_lod.max_error_px"] = 2.5
            s["far_lod.min_impostor_distance_m"] = 35.0
            s["far_lod.tile_size"] = 128
            s["far_lod.max_instances"] = 65536
        "high":
            s["gi.quality"] = "high"
            s["gi.tier"] = "cascade_ssgi"
            s["gi.ssgi_half_res"] = true
            s["gi.ssgi_rays"] = 8
            s["gi.ssgi_steps"] = 24
            s["atmosphere.quality"] = "full"
            s["atmosphere.apply_steps"] = 16
            s["mlab.max_fragments"] = 1048576
            s["upscale.quality_mode"] = "quality"
            s["foliage.attraction_points"] = 2000
            s["gi.budget_ms"] = 2.5
            s["far_lod.max_error_px"] = 1.5
            s["far_lod.min_impostor_distance_m"] = 60.0
            s["far_lod.tile_size"] = 128
            s["far_lod.max_instances"] = 65536
        "ultra":
            s["gi.quality"] = "ultra"
            s["gi.tier"] = "brixel_ssgi"
            s["gi.ssgi_half_res"] = false
            s["gi.ssgi_rays"] = 16
            s["gi.ssgi_steps"] = 32
            s["atmosphere.quality"] = "full"
            s["atmosphere.apply_steps"] = 16
            s["mlab.max_fragments"] = 1048576
            s["upscale.quality_mode"] = "native_aa"
            s["foliage.attraction_points"] = 4000
            s["gi.budget_ms"] = 4.0
            s["far_lod.max_error_px"] = 1.0
            s["far_lod.min_impostor_distance_m"] = 90.0
            s["far_lod.tile_size"] = 256
            s["far_lod.max_instances"] = 131072
    return sanitise(s)["settings"]


static func to_json(settings: Dictionary) -> String:
    return JSON.stringify({
        "version": 1,
        "kind": "tork_render_settings",
        "settings": sanitise(settings)["settings"],
    }, "  ")


## Returns {ok, error, settings, dropped, corrected}.
static func from_json(text: String) -> Dictionary:
    var parsed: Variant = JSON.parse_string(text)
    if typeof(parsed) != TYPE_DICTIONARY:
        return {"ok": false,
            "error": "settings document is not a JSON object"}
    if int(parsed.get("version", 0)) != 1:
        return {"ok": false,
            "error": "unsupported settings document version"}
    var raw: Variant = parsed.get("settings", {})
    if typeof(raw) != TYPE_DICTIONARY:
        return {"ok": false, "error": "settings must be an object"}
    var clean := sanitise(raw)
    clean["ok"] = true
    clean["error"] = ""
    return clean


## ProjectSettings key for a schema key, e.g.
## gi.tier -> tork/render/gi_tier,
## accessibility.locale -> tork/accessibility/locale.
static func project_setting_name(key: String) -> String:
    var parts := key.split(".", false, 1)
    if parts.size() != 2:
        return "tork/render/" + key
    var group := "accessibility" if parts[0] == "accessibility" \
        else "render"
    return "tork/%s/%s_%s" % [group, parts[0], parts[1]]


static func save_to_project_settings(settings: Dictionary) -> void:
    var s: Dictionary = sanitise(settings)["settings"]
    for entry in SCHEMA:
        ProjectSettings.set_setting(
            project_setting_name(entry[0]), s[entry[0]])


static func load_from_project_settings() -> Dictionary:
    var out := defaults()
    var found := false
    for entry in SCHEMA:
        var name := project_setting_name(entry[0])
        if ProjectSettings.has_setting(name):
            out[entry[0]] = ProjectSettings.get_setting(name)
            found = true
    var clean := sanitise(out)
    clean["found"] = found
    return clean
