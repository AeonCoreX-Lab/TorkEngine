//! tork_basis — KTX2 / Basis Universal texture container core for
//! TorkEngine.
//!
//! Basis Universal stores one intermediate encoding (ETC1S for small
//! files, UASTC for high quality) inside a KTX2 container and
//! transcodes it at load time into whatever block format the GPU
//! supports (ASTC on mobile, BC7 on desktop, ETC2 as the ES 3.0
//! baseline, RGBA32 as the universal fallback). This crate is the
//! engine-side container/planning layer for that pipeline:
//!
//! - [`ktx2`] — KTX2 parse/write with full structural validation
//!   (identifier, header, level index, DFD/KVD/SGD offsets, overlap,
//!   smallest-first level storage).
//! - [`dfd`], [`kvd`], [`sgd`] — the three metadata sections.
//! - [`mip`], [`format`] — mip geometry, byte sizing, GPU formats.
//! - [`transcode`] — per-device target selection + output sizing.
//! - [`atlas`] — shelf/skyline texture-group atlas packing.
//! - [`streaming`] — mip-streaming hint metadata + fetch planning.
//! - [`basis_ffi`] — the native Basis encoder/transcoder binding:
//!   feature-gated (`basis-ffi`), built from the pinned upstream
//!   source and linked through our bridge. No Basis codec is
//!   copied or reimplemented here.
//!
//! The default build is pure Rust with zero dependencies.

pub mod atlas;
pub mod basis_ffi;
pub mod dfd;
pub mod error;
pub mod format;
pub mod header;
pub mod ktx2;
pub mod kvd;
pub mod mip;
pub mod sgd;
pub mod streaming;
pub mod transcode;

pub use dfd::Dfd;
pub use error::{BasisError, Result};
pub use format::{GpuFormat, PayloadKind};
pub use header::{Header, Supercompression};
pub use ktx2::{Ktx2Builder, Ktx2File, LevelIndex};
pub use transcode::{GpuCaps, Platform, TranscodePlan};
