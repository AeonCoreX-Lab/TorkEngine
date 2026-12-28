//! tork_crowdvat — VAT / impostor crowd rendering support.
//!
//! Own Rust implementation, zero external dependencies:
//! - `lod`: per-agent crowd LOD tiers (full skeleton -> vertex
//!   animation texture -> impostor -> culled) chosen by distance
//!   with hysteresis, plus a budget allocator that downgrades the
//!   farthest agents first when the frame budget cannot afford
//!   everyone's distance-preferred tier.
//! - `vat`: vertex-animation-texture clip sampling math — frame
//!   pair + blend factor for a time, texel UVs for the
//!   columns-are-vertices / rows-are-frames layout, and decoding
//!   normalised texture values back to positions via clip bounds.
//! - `impostor`: octahedral direction encode/decode for impostor
//!   billboards, and view-grid frame selection.
//! - `bake`: VAT baking — skinned frames -> normalised position /
//!   normal texels, bounds, quantisation error, packed GPU layout.
//! - `impostor_bake`: octahedral atlas baking — triangle soup ->
//!   albedo/coverage + normal/depth atlas, CPU reference
//!   rasteriser, packed GPU layout.
//!
//! The GPU halves live in `gpu/shaders/vat_bake.glsl`,
//! `vat_deform.glsl` and `impostor_bake.glsl`, driven by
//! `gpu/tork_vat_bake_rd.gd` on Godot's RenderingDevice; the CPU
//! encoders/rasteriser here are their ground truth. Draw
//! submission (MultiMesh instancing) remains the caller's.

pub mod bake;
pub mod impostor;
pub mod impostor_bake;
pub mod lod;
pub mod vat;

pub use bake::{BakeError, VatBakePlan};
pub use impostor::{octa_decode, octa_encode};
pub use impostor_bake::{BakeTriangle, ImpostorBakePlan};
pub use lod::{assign_budget, CrowdLod, LodSwitcher, LodThresholds};
pub use vat::{VatClip, VatSample};
