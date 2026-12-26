//! tork_compress — unified compression for TorkEngine.
//!
//! One API over two codecs: **zstd** (best ratio, for save data and asset
//! packs) and **LZ4** (fastest, for per-frame or streaming data). On top
//! of the one-shot blob API there is a streaming chunk API and a
//! save-pack container with named entries and CRC-32 integrity checks at
//! every layer, so corruption is always detected and reported.
//!
//! ```rust
//! use tork_compress::{compress, decompress, Codec, Options};
//!
//! let data = b"the quick brown fox ".repeat(100);
//! let blob = compress(&data, Options::balanced(Codec::Zstd)).unwrap();
//! assert!(blob.len() < data.len());
//! assert_eq!(decompress(&blob).unwrap(), data);
//! ```
//!
//! Licence notes: this module is MIT (AeonCoreX). The `zstd` crate is
//! MIT/Apache-2.0 and bundles the zstd C library, which is BSD-3-Clause.
//! `lz4_flex` is MIT/Apache-2.0, pure Rust. See README.md.

pub mod codec;
pub mod crc;
pub mod error;
pub mod pack;
pub mod stream;

pub use codec::{compress, compress_raw, decompress, decompress_raw, Codec, Options};
pub use crc::{crc32, Crc32};
pub use error::{CompressError, Result};
pub use pack::{EntryInfo, Pack, PackBuilder};
pub use stream::{ChunkCompressor, ChunkDecompressor, DEFAULT_CHUNK_SIZE};
