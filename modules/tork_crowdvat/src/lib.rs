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
//! - `far_impostor`: far terrain/prop/vegetation impostors —
//!   octahedral descriptor contract, screen-space-error LOD
//!   selection (full/cluster/impostor/culled) with hysteresis,
//!   crossfade and screen-size budget allocation.
//! - `impostor_bake`: octahedral atlas baking — triangle soup ->
//!   albedo/coverage + normal/depth atlas, CPU reference
//!   rasteriser, packed GPU layout.
//! - `impostor_submit`: far-impostor render submission — LOD
//!   cut + octahedral tile selection -> per-atlas instanced
//!   billboard batches with packed instance layout, frustum
//!   culling, instance cap and exact accounting.
//!
//! The GPU halves live in `gpu/shaders/vat_bake.glsl`,
//! `vat_deform.glsl` and `impostor_bake.glsl`, driven by
//! `gpu/tork_vat_bake_rd.gd` on Godot's RenderingDevice; the CPU
//! encoders/rasteriser here are their ground truth. Far-impostor
//! draw submission is `impostor_submit` here plus the MultiMesh
//! billboard consumer in `gpu/tork_impostor_submit.gd`.

pub mod bake;
pub mod far_impostor;
pub mod impostor;
pub mod impostor_bake;
pub mod impostor_submit;
pub mod lod;
pub mod vat;

pub use bake::{BakeError, VatBakePlan};
pub use far_impostor::{
    assign_far_budget, screen_error_px, select_far_lod, select_impostor_view, FarImpostorDesc,
    FarImpostorError, FarLodInput, FarLodSwitcher, FarLodThresholds, FarLodTier, FarObjectKind,
    ImpostorChannels, ImpostorViewSelection, ViewProjection,
};
pub use impostor::{octa_decode, octa_encode};
pub use impostor_bake::{BakeTriangle, ImpostorBakePlan};
pub use impostor_submit::{
    build_impostor_submission, desc_from_bake_plan, estimate_geometric_error_m, ImpostorBatch,
    ImpostorCamera, ImpostorInstance, ImpostorObject, ImpostorSubmission, ImpostorSubmitter,
    SubmissionConfig, SubmissionError, SubmissionStats, IMPOSTOR_INSTANCE_BYTES,
};
pub use lod::{assign_budget, CrowdLod, LodSwitcher, LodThresholds};
pub use vat::{VatClip, VatSample};
