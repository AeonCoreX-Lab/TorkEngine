//! CPU/GPU contract tests: the parameter block, the evolve-stage
//! mirror, the dispatch plan, and the shader sources themselves
//! (bindings, push-constant fields, constants, workgroup sizes).
//! No GPU is touched — these pin the contract a RenderingDevice
//! recording must honour, and catch shader/contract drift.

use tork_ocean::contract::{
    evolve_spectrum, DispatchPlan, OceanParams, ParamError, GRAVITY, GPU_MAX_SIZE,
    GPU_MIN_SIZE, IFFT_WORKGROUP, TILE_WORKGROUP,
};
use tork_ocean::gpu::{ifft_push_constants, IfftAxis, ASSEMBLE_SHADER, EVOLVE_SHADER, IFFT_SHADER};
use tork_ocean::Ocean;

fn params(size: usize) -> OceanParams {
    OceanParams { size, ..OceanParams::default() }
}

#[test]
fn params_validation_rejects_each_bad_field() {
    assert!(params(128).validate().is_ok());
    assert!(params(128).validate_gpu().is_ok());

    let mut p = params(100); // not a power of two
    assert_eq!(p.validate(), Err(ParamError::BadSize));
    p = params(2);
    assert_eq!(p.validate(), Err(ParamError::BadSize));
    // CPU accepts 512; the GPU shared-memory row does not.
    assert!(params(512).validate().is_ok());
    assert_eq!(params(512).validate_gpu(), Err(ParamError::BadSize));
    assert_eq!(params(GPU_MIN_SIZE / 2).validate_gpu(), Err(ParamError::BadSize));
    assert!(params(GPU_MAX_SIZE).validate_gpu().is_ok());

    p = params(64);
    p.patch = 0.0;
    assert_eq!(p.validate(), Err(ParamError::BadPatch));
    p = params(64);
    p.amplitude = -1.0;
    assert_eq!(p.validate(), Err(ParamError::BadAmplitude));
    p = params(64);
    p.wind_speed = f32::NAN;
    assert_eq!(p.validate(), Err(ParamError::BadWindSpeed));
    p = params(64);
    p.wind_dir = (0.0, 0.0);
    assert_eq!(p.validate(), Err(ParamError::BadWindDirection));
    p = params(64);
    p.choppiness = -0.5;
    assert_eq!(p.validate(), Err(ParamError::BadChoppiness));
    // Zero amplitude / wind / choppiness are legal (flat sea).
    p = params(64);
    p.amplitude = 0.0;
    p.wind_speed = 0.0;
    p.choppiness = 0.0;
    assert!(p.validate().is_ok());
}

#[test]
fn push_constants_layout_is_stable() {
    let mut p = params(128);
    p.patch = 200.0;
    p.choppiness = 1.25;
    p.amplitude = 2.0;
    p.wind_speed = 15.0;
    p.wind_dir = (3.0, 4.0); // normalised to (0.6, 0.8)
    let pc = p.push_constants(2.5);
    assert_eq!(pc.len(), 8);
    assert_eq!(&pc[0..6], &[128.0, 200.0, 2.5, 1.25, 2.0, 15.0]);
    assert!((pc[6] - 0.6).abs() < 1e-6 && (pc[7] - 0.8).abs() < 1e-6);

    // IFFT axis selector rides in slot 4, everything else intact.
    let rows = ifft_push_constants(&p, 2.5, IfftAxis::Rows);
    let cols = ifft_push_constants(&p, 2.5, IfftAxis::Columns);
    assert_eq!(rows[4], 0.0);
    assert_eq!(cols[4], 1.0);
    assert_eq!(&rows[0..4], &pc[0..4]);
    assert_eq!(&cols[5..8], &pc[5..8]);
}

#[test]
fn wave_vector_wraps_negative_frequencies() {
    let p = params(64); // patch 200
    let step = 2.0 * std::f32::consts::PI / 200.0;
    assert_eq!(p.wave_vector(0, 0), (0.0, 0.0));
    let (kx, ky) = p.wave_vector(1, 63);
    assert!((kx - step).abs() < 1e-7);
    assert!((ky + step).abs() < 1e-7, "index 63 of 64 wraps to -1");
    // Nyquist index maps to -N/2 by the shared convention.
    let (kx, _) = p.wave_vector(32, 0);
    assert!((kx + 32.0 * step).abs() < 1e-6);
}

#[test]
fn phillips_spectrum_shape() {
    let p = params(64); // wind 12 m/s along +X, amplitude 1
    assert_eq!(p.phillips(0.0, 0.0), 0.0, "no DC offset");
    // Energy concentrated along the wind: same |k|, along vs across.
    let along = p.phillips(0.1, 0.0);
    let across = p.phillips(0.0, 0.1);
    assert!(along > 0.0);
    assert_eq!(across, 0.0, "Phillips |k_hat.w_hat|^2 kills cross-wind");
    // Stronger wind moves energy to longer waves: at small k the
    // storm spectrum exceeds the calm one.
    let mut storm = p;
    storm.wind_speed = 25.0;
    let mut calm = p;
    calm.wind_speed = 4.0;
    assert!(storm.phillips(0.02, 0.0) > calm.phillips(0.02, 0.0));
    // Dispersion: omega = sqrt(g|k|), monotone in |k|.
    assert_eq!(OceanParams::dispersion(0.0, 0.0), 0.0);
    let w1 = OceanParams::dispersion(0.1, 0.0);
    let w2 = OceanParams::dispersion(0.4, 0.0);
    assert!((w1 - (GRAVITY * 0.1).sqrt()).abs() < 1e-6);
    assert!(w2 > w1);
}

#[test]
fn evolve_spectrum_is_hermitian_and_matches_cpu_reference() {
    let ocean = Ocean::new(64, 100.0, 12.0, 7);
    let p = *ocean.params();
    let (height, disp_x, disp_z) = evolve_spectrum(&p, ocean.initial_spectrum(), 1.25);
    let n = p.size;
    assert_eq!(height.len(), n * n);
    // Hermitian symmetry h(-k) = conj(h(k)) is what makes the IFFT
    // output real; check every pair.
    for y in 0..n {
        for x in 0..n {
            let a = height[y * n + x];
            let b = height[((n - y) % n) * n + ((n - x) % n)];
            assert!((a[0] - b[0]).abs() < 1e-5, "re at {x},{y}");
            assert!((a[1] + b[1]).abs() < 1e-5, "im at {x},{y}");
        }
    }
    // k = 0: Phillips is zero there, so h0(0) = 0 and the evolved
    // spectrum keeps zero mean.
    assert_eq!(height[0], [0.0, 0.0]);
    assert_eq!(disp_x[0], [0.0, 0.0]);
    assert_eq!(disp_z[0], [0.0, 0.0]);
    // Displacement spectra are -i*lambda*(k/|k|)*h: magnitudes scale
    // with the direction cosines.
    let (x, y) = (3usize, 5usize);
    let (kx, ky) = p.wave_vector(x, y);
    let k = (kx * kx + ky * ky).sqrt();
    let h = height[y * n + x];
    let h_mag = (h[0] * h[0] + h[1] * h[1]).sqrt();
    let dx = disp_x[y * n + x];
    let dx_mag = (dx[0] * dx[0] + dx[1] * dx[1]).sqrt();
    let expect = p.choppiness * (kx / k).abs() * h_mag;
    assert!((dx_mag - expect).abs() < 1e-5, "{dx_mag} vs {expect}");
    // Zero choppiness -> zero displacement spectra, height intact.
    let mut flat = p;
    flat.choppiness = 0.0;
    let (h2, dx2, dz2) = evolve_spectrum(&flat, ocean.initial_spectrum(), 1.25);
    assert_eq!(h2, height);
    assert!(dx2.iter().all(|s| *s == [0.0, 0.0]));
    assert!(dz2.iter().all(|s| *s == [0.0, 0.0]));
}

#[test]
fn initial_spectrum_is_deterministic_and_seed_sensitive() {
    let a = Ocean::new(32, 50.0, 8.0, 99);
    let b = Ocean::new(32, 50.0, 8.0, 99);
    let c = Ocean::new(32, 50.0, 8.0, 100);
    assert_eq!(a.initial_spectrum(), b.initial_spectrum());
    assert_ne!(a.initial_spectrum(), c.initial_spectrum());
    assert_eq!(a.initial_spectrum().len(), 32 * 32);
    // h0(0) is exactly zero (Phillips DC term).
    assert_eq!(a.initial_spectrum()[0], [0.0, 0.0]);
}

#[test]
fn dispatch_plan_groups_and_budget() {
    let plan = DispatchPlan::for_params(&params(256)).unwrap();
    assert_eq!(plan.evolve_groups, (32, 32)); // 256/8 tiles
    assert_eq!(plan.assemble_groups, (32, 32));
    assert_eq!(plan.ifft_row_groups, (256, 1));
    assert_eq!(plan.ifft_col_groups, (256, 1));
    assert_eq!(plan.total_dispatches, 8);
    // 9 textures x 256x256 x 16 B.
    assert_eq!(plan.texture_bytes, 9 * 256 * 256 * 16);

    let plan = DispatchPlan::for_params(&params(64)).unwrap();
    assert_eq!(plan.evolve_groups, (8, 8));
    assert_eq!(plan.texture_bytes, 9 * 64 * 64 * 16);

    assert_eq!(
        DispatchPlan::for_params(&params(512)),
        Err(ParamError::BadSize)
    );
}

#[test]
fn shader_sources_carry_the_contract() {
    for (name, src) in [
        ("evolve", EVOLVE_SHADER),
        ("ifft", IFFT_SHADER),
        ("assemble", ASSEMBLE_SHADER),
    ] {
        assert!(src.starts_with("#[compute]"), "{name} Godot RD header");
        assert!(src.contains("#version 450"), "{name} GLSL version");
        assert!(src.contains("layout(push_constant, std430)"), "{name} push block");
        // Push-constant field order is the contract layout.
        let fields = ["float size;", "float patch_size;", "float time;", "float choppiness;"];
        let mut at = 0;
        for f in fields {
            let pos = src[at..].find(f).unwrap_or_else(|| panic!("{name} missing {f}"));
            at += pos + f.len();
        }
    }
    // Evolve: bindings 0..3, 8x8 tiles, gravity literal matches.
    assert!(EVOLVE_SHADER.contains(&format!(
        "local_size_x = {TILE_WORKGROUP}, local_size_y = {TILE_WORKGROUP}"
    )));
    for b in 0..4 {
        assert!(EVOLVE_SHADER.contains(&format!("binding = {b}")), "evolve binding {b}");
    }
    assert!(EVOLVE_SHADER.contains(&format!("GRAVITY = {GRAVITY}")));
    assert!(EVOLVE_SHADER.contains("h0_tex"));
    // IFFT: 256-thread workgroup, shared row, axis selector.
    assert!(IFFT_SHADER.contains(&format!("local_size_x = {IFFT_WORKGROUP}")));
    assert!(IFFT_SHADER.contains(&format!("shared vec2 row_data[{IFFT_WORKGROUP}]")));
    assert!(IFFT_SHADER.contains("float axis;"));
    assert!(IFFT_SHADER.contains("barrier()"));
    // Assemble: bindings 0..4, displacement + normal outputs.
    for b in 0..5 {
        assert!(ASSEMBLE_SHADER.contains(&format!("binding = {b}")), "assemble binding {b}");
    }
    assert!(ASSEMBLE_SHADER.contains("displacement_img"));
    assert!(ASSEMBLE_SHADER.contains("normal_img"));
}
