//! tork_rd_deep — RenderingDevice deep-level planning/reference
//! layer for TorkEngine (own Rust, zero dependencies).
//!
//! TorkEngine has one renderer: Godot's RenderingDevice (Vulkan).
//! Existing crates cover cascade/brixel GI (`tork_gi`), contact
//! shadows/SSGI/CAS/atmosphere (`tork_postfx`), bend field
//! (`tork_foliage`) and FFT ocean (`tork_ocean`). This crate adds
//! the deepening layer those passes were missing, studied from
//! open-source engines and implemented in own style:
//!
//! - [`gi`]: probe hysteresis with change detection, budgeted
//!   probe scheduling, Chebyshev leak-reduction visibility
//!   (O3DE Atom DiffuseProbeGrid / DDGI ideas).
//! - [`shadows`]: practical cascade splits, texel snapping,
//!   PCSS penumbra, slope-scaled normal bias, cascade cross-fade
//!   (Filament CSM/PCSS, WickedEngine cascaded PCF ideas).
//! - [`post`]: GTAO horizon visibility, multi-bounce AO tint,
//!   ACES filmic + eye-adaptation exposure (Filament/XeGTAO,
//!   O3DE Atom display mapper ideas).
//! - [`foliage`]: travelling wind gusts, height-quadratic bend,
//!   alpha-card LOD threshold fade, leaf wrap translucency.
//! - [`water`]: Beer-Lambert depth absorption, shore/crest foam,
//!   Schlick fresnel, detail-normal distance fade.
//!
//! Honest status: CPU reference/planning layer, unit-tested.
//! GPU shader wiring into the `gpu/` CompositorEffect harness
//! and real-device visual/FPS proof are follow-up work; nothing
//! here claims phone performance.

#![forbid(unsafe_code)]

pub mod foliage;
pub mod gi;
pub mod post;
pub mod shadows;
pub mod water;
