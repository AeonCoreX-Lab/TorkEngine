//! GPU compute port: shader sources and the dispatch sequence.
//!
//! Three Godot RenderingDevice compute shaders (GLSL 450, the same
//! `#[compute]` format as `examples/fsr_compositor/shaders/`):
//!
//! 1. [`EVOLVE_SHADER`] — `h0(k)` -> height/disp-X/disp-Z spectra
//!    (Tessendorf time evolution + choppy displacement spectra).
//! 2. [`IFFT_SHADER`] — one axis of the inverse FFT per dispatch;
//!    rows then columns for each of the three spectra (6 dispatches).
//! 3. [`ASSEMBLE_SHADER`] — spatial fields -> displacement texture
//!    `(dx, height, dz, foam)` + normal texture `(n.xyz, jacobian)`.
//!
//! Recording sequence per frame (all textures RGBA32F, complex
//! values in RG; sizes and groups from
//! [`crate::contract::DispatchPlan`]):
//!
//! ```text
//! upload once:  h0 texture from Ocean::initial_spectrum()
//! per frame:
//!   evolve    bindings: 0 h0, 1 height_spec, 2 disp_x_spec, 3 disp_z_spec
//!   ifft x6   bindings: 0 <field>_spec, 1 <field>_spatial
//!             (rows: axis=0, then columns: axis=1, ping-ponging
//!             spec/spatial textures between the two passes)
//!   assemble  bindings: 0 height, 1 disp_x, 2 disp_z,
//!             3 displacement out, 4 normal out
//! ```
//!
//! Honest status: the shaders are source-complete and their
//! bindings/push constants are pinned to the CPU contract by tests,
//! and the evolve stage's math is mirrored in
//! [`crate::contract::evolve_spectrum`] with parity tests against
//! the CPU reference. They have **not** been dispatched on a GPU in
//! this environment (no GPU/Vulkan device here); a RenderingDevice
//! run on real hardware is still required before claiming GPU
//! output or performance. See the crate README.

use crate::contract::OceanParams;

/// Stage 1 shader source (`shaders/ocean_evolve.glsl`).
pub const EVOLVE_SHADER: &str = include_str!("../shaders/ocean_evolve.glsl");
/// Stage 2 shader source (`shaders/ocean_ifft.glsl`).
pub const IFFT_SHADER: &str = include_str!("../shaders/ocean_ifft.glsl");
/// Stage 3 shader source (`shaders/ocean_assemble.glsl`).
pub const ASSEMBLE_SHADER: &str = include_str!("../shaders/ocean_assemble.glsl");

/// All stages in dispatch order (the IFFT stage repeats per field
/// and axis; see the module docs).
pub const SHADER_STAGES: [(&str, &str); 3] = [
    ("ocean_evolve", EVOLVE_SHADER),
    ("ocean_ifft", IFFT_SHADER),
    ("ocean_assemble", ASSEMBLE_SHADER),
];

/// Which axis an IFFT dispatch transforms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IfftAxis {
    Rows,
    Columns,
}

/// Push constants for an IFFT dispatch: the shared
/// [`OceanParams::push_constants`] block with the axis selector in
/// slot 4 (the `amplitude` slot, unused by this stage — documented
/// in `ocean_ifft.glsl`).
pub fn ifft_push_constants(params: &OceanParams, time: f32, axis: IfftAxis) -> [f32; 8] {
    let mut pc = params.push_constants(time);
    pc[4] = match axis {
        IfftAxis::Rows => 0.0,
        IfftAxis::Columns => 1.0,
    };
    pc
}
