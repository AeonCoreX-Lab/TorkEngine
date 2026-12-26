//! The KTX2 container: parse, validate and write whole files.
//!
//! Canonical section order written here (and expected on parse):
//! header + level index, DFD, KVD, 8-aligned SGD, then mip level
//! data **smallest level first** — the KTX2 streaming-friendly order,
//! so a loader can show the tiny levels while the base level is
//! still downloading. The level *index* stays largest-first.

use crate::dfd::Dfd;
use crate::error::{put_u64, u64le, BasisError, Result};
use crate::format::PayloadKind;
use crate::header::{Header, Supercompression, HEADER_BYTES, LEVEL_INDEX_BYTES};
use crate::kvd::{parse_kvd, write_kvd, KeyValue};
use crate::mip::{align_up, level_alignment};
use crate::sgd::Sgd;

/// One level-index entry: where a level's stored bytes live.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LevelIndex {
    pub byte_offset: u64,
    /// Stored bytes (supercompressed size when applicable).
    pub byte_length: u64,
    /// Bytes after undoing supercompression; equal to `byte_length`
    /// with no supercompression, 0 for BasisLZ.
    pub uncompressed_byte_length: u64,
}

/// A fully parsed and validated KTX2 file. Level payloads are kept
/// as owned byte vectors, largest level first (`levels[0]` is the
/// base level), regardless of their on-disk order.
#[derive(Clone, PartialEq, Debug)]
pub struct Ktx2File {
    pub header: Header,
    pub dfd: Dfd,
    pub key_values: Vec<KeyValue>,
    /// Present exactly for BasisLZ/ETC1S payloads.
    pub sgd: Option<Sgd>,
    pub level_index: Vec<LevelIndex>,
    pub levels: Vec<Vec<u8>>,
}

fn check_section(
    what: &'static str,
    offset: u64,
    length: u64,
    file_len: u64,
    min_offset: u64,
) -> Result<(u64, u64)> {
    if length == 0 {
        return Ok((offset, offset));
    }
    if offset < min_offset || offset.checked_add(length).is_none_or(|end| end > file_len) {
        return Err(BasisError::SectionOutOfBounds { what, offset, length, file_len });
    }
    Ok((offset, offset + length))
}

impl Ktx2File {
    /// Parse and validate a complete KTX2 file.
    ///
    /// Validation, beyond the header field rules: every section and
    /// level lies inside the file, after the level index, and no two
    /// sections overlap; `dfdByteLength == dfdTotalSize`; KVD parses
    /// exactly; SGD structure and slice bounds check out for BasisLZ;
    /// level lengths agree with the supercompression scheme; levels
    /// are stored smallest-first; Basis payloads have
    /// `vkFormat == 0` and a scheme matching their DFD colour model.
    pub fn parse(bytes: &[u8]) -> Result<Ktx2File> {
        let header = Header::parse(bytes)?;
        let file_len = bytes.len() as u64;
        let index_end = header.level_index_end();
        if file_len < index_end {
            return Err(BasisError::Truncated {
                what: "level index",
                needed: index_end as usize,
                have: bytes.len(),
            });
        }
        let mut level_index = Vec::with_capacity(header.stored_levels() as usize);
        for i in 0..header.stored_levels() as usize {
            let at = HEADER_BYTES + i * LEVEL_INDEX_BYTES;
            level_index.push(LevelIndex {
                byte_offset: u64le(bytes, at),
                byte_length: u64le(bytes, at + 8),
                uncompressed_byte_length: u64le(bytes, at + 16),
            });
        }

        // Section bounds + pairwise overlap.
        let mut ranges: Vec<(&'static str, u64, u64)> =
            vec![("header+level index", 0, index_end)];
        let mut add = |what: &'static str, offset: u64, length: u64| -> Result<()> {
            let (start, end) = check_section(what, offset, length, file_len, index_end)?;
            if length > 0 {
                for &(other, os, oe) in &ranges {
                    if start < oe && os < end {
                        return Err(BasisError::OverlappingSections { a: other, b: what });
                    }
                }
                ranges.push((what, start, end));
            }
            Ok(())
        };
        add("DFD", header.dfd_byte_offset as u64, header.dfd_byte_length as u64)?;
        add("KVD", header.kvd_byte_offset as u64, header.kvd_byte_length as u64)?;
        add("SGD", header.sgd_byte_offset, header.sgd_byte_length)?;
        for (i, lvl) in level_index.iter().enumerate() {
            if lvl.byte_length == 0 {
                return Err(BasisError::InvalidLevel("level byteLength must be > 0"));
            }
            // Leak-free static-ish label: levels share one name; the
            // index is recoverable from the offset in the message.
            let _ = i;
            add("mip level", lvl.byte_offset, lvl.byte_length)?;
        }

        // Level length rules per scheme + smallest-first storage.
        for lvl in &level_index {
            match header.supercompression {
                Supercompression::None => {
                    if lvl.uncompressed_byte_length != lvl.byte_length {
                        return Err(BasisError::InvalidLevel(
                            "uncompressedByteLength must equal byteLength without supercompression",
                        ));
                    }
                }
                Supercompression::BasisLz => {
                    if lvl.uncompressed_byte_length != 0 {
                        return Err(BasisError::InvalidLevel(
                            "BasisLZ uncompressedByteLength must be 0",
                        ));
                    }
                }
                Supercompression::Zstandard | Supercompression::Zlib => {
                    if lvl.uncompressed_byte_length == 0 {
                        return Err(BasisError::InvalidLevel(
                            "supercompressed level needs uncompressedByteLength > 0",
                        ));
                    }
                }
            }
        }
        for pair in level_index.windows(2) {
            // Index is largest-first; storage is smallest-first, so
            // offsets strictly decrease along the index.
            if pair[0].byte_offset <= pair[1].byte_offset {
                return Err(BasisError::InvalidLevel(
                    "levels must be stored smallest-first",
                ));
            }
        }

        let dfd_at = header.dfd_byte_offset as usize;
        let dfd = Dfd::parse(&bytes[dfd_at..dfd_at + header.dfd_byte_length as usize])?;
        let key_values = if header.kvd_byte_length > 0 {
            let at = header.kvd_byte_offset as usize;
            parse_kvd(&bytes[at..at + header.kvd_byte_length as usize])?
        } else {
            Vec::new()
        };
        let sgd = if header.sgd_byte_length > 0 {
            let at = header.sgd_byte_offset as usize;
            let expected = Sgd::expected_image_count(
                header.stored_levels(),
                header.stored_layers(),
                header.face_count,
            );
            let sgd = Sgd::parse(&bytes[at..at + header.sgd_byte_length as usize], expected)?;
            let lengths: Vec<u64> = level_index.iter().map(|l| l.byte_length).collect();
            let per_level = (header.stored_layers() * header.face_count) as usize;
            sgd.validate_slices(&lengths, per_level)?;
            Some(sgd)
        } else {
            None
        };

        let file = Ktx2File {
            header,
            dfd,
            key_values,
            sgd,
            levels: level_index
                .iter()
                .map(|l| {
                    bytes[l.byte_offset as usize..(l.byte_offset + l.byte_length) as usize]
                        .to_vec()
                })
                .collect(),
            level_index,
        };
        file.validate_payload_consistency()?;
        Ok(file)
    }

    /// DFD colour model, scheme and `vkFormat` must tell one story.
    fn validate_payload_consistency(&self) -> Result<()> {
        let scheme = self.header.supercompression;
        if self.dfd.is_etc1s() {
            if scheme != Supercompression::BasisLz {
                return Err(BasisError::InvalidDfd(
                    "ETC1S payload requires BasisLZ supercompression",
                ));
            }
            if self.header.vk_format != 0 {
                return Err(BasisError::InvalidHeader(
                    "ETC1S payload requires vkFormat VK_FORMAT_UNDEFINED (0)",
                ));
            }
            if self.sgd.is_none() {
                return Err(BasisError::InvalidSgd("ETC1S payload requires SGD"));
            }
        }
        if self.dfd.is_uastc() {
            if scheme == Supercompression::BasisLz {
                return Err(BasisError::InvalidDfd(
                    "UASTC payload must not use BasisLZ supercompression",
                ));
            }
            if self.header.vk_format != 0 {
                return Err(BasisError::InvalidHeader(
                    "UASTC payload requires vkFormat VK_FORMAT_UNDEFINED (0)",
                ));
            }
        }
        if scheme == Supercompression::BasisLz && !self.dfd.is_etc1s() {
            return Err(BasisError::InvalidDfd(
                "BasisLZ supercompression requires an ETC1S DFD",
            ));
        }
        Ok(())
    }

    /// What payload this file carries (ETC1S / UASTC / plain).
    pub fn payload_kind(&self) -> PayloadKind {
        if self.dfd.is_etc1s() {
            PayloadKind::Etc1s
        } else if self.dfd.is_uastc() {
            if self.header.supercompression == Supercompression::None {
                PayloadKind::Uastc
            } else {
                PayloadKind::UastcSupercompressed
            }
        } else {
            PayloadKind::Plain
        }
    }

    pub fn has_alpha(&self) -> bool {
        self.dfd.has_alpha()
    }
    pub fn is_srgb(&self) -> bool {
        self.dfd.is_srgb()
    }
    /// Stored bytes of all levels (what the file spends on texels).
    pub fn stored_level_bytes(&self) -> u64 {
        self.level_index.iter().map(|l| l.byte_length).sum()
    }

    /// Serialise in canonical section order. The header's section
    /// offsets are recomputed; dimension/format fields are taken
    /// from `self.header`. Inverse of [`Ktx2File::parse`] up to
    /// section placement and padding.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        if self.levels.len() != self.header.stored_levels() as usize {
            return Err(BasisError::InvalidInput(
                "level payload count does not match header levelCount",
            ));
        }
        if self.levels.iter().any(|l| l.is_empty()) {
            return Err(BasisError::InvalidInput("level payloads must be non-empty"));
        }
        self.validate_payload_consistency()?;

        let dfd_bytes = self.dfd.to_bytes();
        let kvd_bytes = write_kvd(&self.key_values);
        let sgd_bytes = self.sgd.as_ref().map(|s| s.to_bytes()).unwrap_or_default();
        if self.header.supercompression.has_global_data() != !sgd_bytes.is_empty() {
            return Err(BasisError::InvalidInput(
                "SGD presence does not match supercompression scheme",
            ));
        }

        let index_end = self.header.level_index_end();
        let dfd_offset = index_end;
        let kvd_offset = dfd_offset + dfd_bytes.len() as u64;
        let after_kvd = kvd_offset + kvd_bytes.len() as u64;
        let sgd_offset = if sgd_bytes.is_empty() {
            0
        } else {
            align_up(after_kvd, 8)
        };
        let mut cursor = if sgd_bytes.is_empty() {
            after_kvd
        } else {
            sgd_offset + sgd_bytes.len() as u64
        };

        // Levels smallest-first; un-supercompressed levels get
        // mipPadding to lcm(texelBlockSize, 4).
        let alignment = if self.header.supercompression == Supercompression::None {
            level_alignment(self.dfd.block_bytes())
        } else {
            1
        };
        let mut offsets = vec![0u64; self.levels.len()];
        for i in (0..self.levels.len()).rev() {
            cursor = align_up(cursor, alignment);
            offsets[i] = cursor;
            cursor += self.levels[i].len() as u64;
        }

        let mut header = self.header;
        header.dfd_byte_offset = dfd_offset as u32;
        header.dfd_byte_length = dfd_bytes.len() as u32;
        header.kvd_byte_offset = if kvd_bytes.is_empty() { 0 } else { kvd_offset as u32 };
        header.kvd_byte_length = kvd_bytes.len() as u32;
        header.sgd_byte_offset = sgd_offset;
        header.sgd_byte_length = sgd_bytes.len() as u64;
        header.validate_fields()?;

        let mut out = Vec::with_capacity(cursor as usize);
        header.write_to(&mut out);
        for (i, level) in self.levels.iter().enumerate() {
            put_u64(&mut out, offsets[i]);
            put_u64(&mut out, level.len() as u64);
            let uncompressed = match header.supercompression {
                Supercompression::None => level.len() as u64,
                Supercompression::BasisLz => 0,
                // Preserve the parsed value; a hand-built file must
                // have set it in level_index.
                _ => self
                    .level_index
                    .get(i)
                    .map(|l| l.uncompressed_byte_length)
                    .filter(|&n| n > 0)
                    .ok_or(BasisError::InvalidInput(
                        "supercompressed level needs uncompressedByteLength",
                    ))?,
            };
            put_u64(&mut out, uncompressed);
        }
        debug_assert_eq!(out.len() as u64, index_end);
        out.extend_from_slice(&dfd_bytes);
        out.extend_from_slice(&kvd_bytes);
        if !sgd_bytes.is_empty() {
            out.resize(sgd_offset as usize, 0);
            out.extend_from_slice(&sgd_bytes);
        }
        for i in (0..self.levels.len()).rev() {
            out.resize(offsets[i] as usize, 0);
            out.extend_from_slice(&self.levels[i]);
        }
        debug_assert_eq!(out.len() as u64, cursor);
        Ok(out)
    }
}

/// Builder for new KTX2 files (cooked textures, tests, tooling).
/// Payload bytes are supplied by the caller — encoding them (Basis
/// or otherwise) is outside this crate's container layer.
pub struct Ktx2Builder {
    header: Header,
    dfd: Dfd,
    key_values: Vec<KeyValue>,
    sgd: Option<Sgd>,
    levels: Vec<Vec<u8>>,
    uncompressed_lengths: Vec<u64>,
}

impl Ktx2Builder {
    pub fn new(width: u32, height: u32, dfd: Dfd, scheme: Supercompression) -> Ktx2Builder {
        Ktx2Builder {
            header: Header {
                vk_format: 0,
                type_size: 1,
                pixel_width: width,
                pixel_height: height,
                pixel_depth: 0,
                layer_count: 0,
                face_count: 1,
                level_count: 1,
                supercompression: scheme,
                dfd_byte_offset: 0,
                dfd_byte_length: 0,
                kvd_byte_offset: 0,
                kvd_byte_length: 0,
                sgd_byte_offset: 0,
                sgd_byte_length: 0,
            },
            dfd,
            key_values: Vec::new(),
            sgd: None,
            levels: Vec::new(),
            uncompressed_lengths: Vec::new(),
        }
    }
    pub fn vk_format(mut self, vk_format: u32, type_size: u32) -> Self {
        self.header.vk_format = vk_format;
        self.header.type_size = type_size;
        self
    }
    pub fn depth(mut self, depth: u32) -> Self {
        self.header.pixel_depth = depth;
        self
    }
    pub fn layers(mut self, layers: u32) -> Self {
        self.header.layer_count = layers;
        self
    }
    pub fn faces(mut self, faces: u32) -> Self {
        self.header.face_count = faces;
        self
    }
    pub fn key_value(mut self, key: &str, value: impl Into<Vec<u8>>) -> Result<Self> {
        crate::kvd::set(&mut self.key_values, key, value.into())?;
        Ok(self)
    }
    pub fn sgd(mut self, sgd: Sgd) -> Self {
        self.sgd = Some(sgd);
        self
    }
    /// Append one mip level, largest first. `uncompressed_len` only
    /// matters for Zstd/zlib schemes (0 = same as stored).
    pub fn level(mut self, payload: Vec<u8>, uncompressed_len: u64) -> Self {
        self.uncompressed_lengths.push(uncompressed_len);
        self.levels.push(payload);
        self
    }
    pub fn build(self) -> Result<Ktx2File> {
        if self.levels.is_empty() {
            return Err(BasisError::InvalidInput("at least one mip level is required"));
        }
        let mut header = self.header;
        header.level_count = self.levels.len() as u32;
        // Placeholder section index so field validation can run;
        // to_bytes() recomputes the real offsets.
        header.dfd_byte_offset = header.level_index_end() as u32;
        header.dfd_byte_length = self.dfd.to_bytes().len() as u32;
        if self.sgd.is_some() {
            header.sgd_byte_offset = 8;
            header.sgd_byte_length = 1;
        }
        header.validate_fields()?;
        let level_index = self
            .levels
            .iter()
            .zip(&self.uncompressed_lengths)
            .map(|(l, &u)| LevelIndex {
                byte_offset: 0, // recomputed by to_bytes
                byte_length: l.len() as u64,
                uncompressed_byte_length: u,
            })
            .collect();
        let file = Ktx2File {
            header,
            dfd: self.dfd,
            key_values: self.key_values,
            sgd: self.sgd,
            level_index,
            levels: self.levels,
        };
        file.validate_payload_consistency()?;
        // Prove the built file serialises and re-parses cleanly.
        let bytes = file.to_bytes()?;
        Ktx2File::parse(&bytes)
    }
}
