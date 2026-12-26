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
//!
//! Honest status: CPU-side math only. No baking tool (skeleton ->
//! VAT texture), no shader, no renderer integration here; the
//! caller owns textures and draw submission. See README.

pub mod impostor;
pub mod lod;
pub mod vat;

pub use impostor::{octa_decode, octa_encode};
pub use lod::{assign_budget, CrowdLod, LodSwitcher, LodThresholds};
pub use vat::{VatClip, VatSample};
