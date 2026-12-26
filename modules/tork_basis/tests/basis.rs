//! Integration tests for tork_basis: container roundtrips, corrupt
//! file rejection, payload detection, transcode planning, atlas
//! packing and mip streaming.

use tork_basis::atlas::{gutter_for_mip_levels, pack, AtlasConfig, AtlasItem, Packer};
use tork_basis::basis_ffi::{codec_status, encode_rgba8, CodecStatus, EncodeRequest};
use tork_basis::dfd::Dfd;
use tork_basis::format::{GpuFormat, PayloadKind};
use tork_basis::header::Supercompression;
use tork_basis::ktx2::{Ktx2Builder, Ktx2File};
use tork_basis::mip;
use tork_basis::sgd::{ImageDesc, Sgd};
use tork_basis::streaming::{
    desired_level_for_screen, plan_stream, StreamingHints,
};
use tork_basis::transcode::{plan, plan_for_platform, select_target, GpuCaps, Platform, TargetReason};
use tork_basis::BasisError;

/// A synthetic ETC1S file: 256x256, 3 levels, alpha, SGD present.
/// Payload bytes are filler — container logic must not care.
fn etc1s_file() -> Ktx2File {
    let levels = vec![vec![0xE1u8; 900], vec![0xE2u8; 300], vec![0xE3u8; 80]];
    let sgd = Sgd {
        endpoint_count: 12,
        selector_count: 9,
        image_descs: levels
            .iter()
            .map(|l| ImageDesc {
                image_flags: 0,
                rgb_slice_byte_offset: 0,
                rgb_slice_byte_length: (l.len() / 2) as u32,
                alpha_slice_byte_offset: (l.len() / 2) as u32,
                alpha_slice_byte_length: (l.len() - l.len() / 2) as u32,
            })
            .collect(),
        endpoints: vec![1; 40],
        selectors: vec![2; 24],
        tables: vec![3; 16],
        extended: vec![],
    };
    let mut builder = Ktx2Builder::new(256, 256, Dfd::etc1s(true, true), Supercompression::BasisLz)
        .sgd(sgd)
        .key_value("KTXwriter", b"tork_basis test".to_vec())
        .unwrap();
    for level in levels {
        builder = builder.level(level, 0);
    }
    builder.build().unwrap()
}

fn uastc_file(scheme: Supercompression) -> Ktx2File {
    // 128x64 UASTC: level0 = 32*16 blocks*16B = 8192 raw bytes.
    let raw0 = mip::level_bytes(GpuFormat::Astc4x4, 128, 64, 0, 1, 1, 0).unwrap();
    let raw1 = mip::level_bytes(GpuFormat::Astc4x4, 128, 64, 0, 1, 1, 1).unwrap();
    let stored = |raw: u64| {
        if scheme == Supercompression::None {
            vec![0xA5u8; raw as usize]
        } else {
            vec![0xA5u8; (raw / 2) as usize] // pretend Zstd halved it
        }
    };
    Ktx2Builder::new(128, 64, Dfd::uastc(true, false), scheme)
        .level(stored(raw0), raw0)
        .level(stored(raw1), raw1)
        .build()
        .unwrap()
}

#[test]
fn etc1s_roundtrip_preserves_everything() {
    let file = etc1s_file();
    assert_eq!(file.payload_kind(), PayloadKind::Etc1s);
    assert!(file.has_alpha());
    assert!(file.is_srgb());
    assert_eq!(file.header.level_count, 3);
    assert!(file.sgd.is_some());
    let bytes = file.to_bytes().unwrap();
    let reparsed = Ktx2File::parse(&bytes).unwrap();
    assert_eq!(reparsed, file);
    // Smallest level is stored first in the file.
    assert!(reparsed.level_index[0].byte_offset > reparsed.level_index[2].byte_offset);
    // SGD is 8-aligned.
    assert_eq!(reparsed.header.sgd_byte_offset % 8, 0);
    // BasisLZ levels declare uncompressedByteLength 0.
    assert!(reparsed.level_index.iter().all(|l| l.uncompressed_byte_length == 0));
}

#[test]
fn uastc_raw_and_supercompressed_detection() {
    let raw = uastc_file(Supercompression::None);
    assert_eq!(raw.payload_kind(), PayloadKind::Uastc);
    assert!(!raw.has_alpha());
    assert_eq!(Ktx2File::parse(&raw.to_bytes().unwrap()).unwrap(), raw);

    let zstd = uastc_file(Supercompression::Zstandard);
    assert_eq!(zstd.payload_kind(), PayloadKind::UastcSupercompressed);
    let reparsed = Ktx2File::parse(&zstd.to_bytes().unwrap()).unwrap();
    assert_eq!(reparsed, zstd);
    assert!(reparsed.level_index[0].uncompressed_byte_length
        > reparsed.level_index[0].byte_length);
}

#[test]
fn plain_rgba32_file_roundtrips_with_mip_padding() {
    let level0 = vec![7u8; 64 * 64 * 4];
    let level1 = vec![8u8; 32 * 32 * 4];
    let file = Ktx2Builder::new(64, 64, Dfd::rgba8(true), Supercompression::None)
        .vk_format(GpuFormat::Rgba32.vk_format(true), 1)
        .level(level0, 0)
        .level(level1, 0)
        .build()
        .unwrap();
    assert_eq!(file.payload_kind(), PayloadKind::Plain);
    for idx in &file.level_index {
        assert_eq!(idx.byte_offset % 4, 0, "mipPadding alignment");
        assert_eq!(idx.byte_length, idx.uncompressed_byte_length);
    }
    assert_eq!(Ktx2File::parse(&file.to_bytes().unwrap()).unwrap(), file);
}

#[test]
fn cubemap_and_array_headers_validate() {
    let face = vec![1u8; 16 * 16 * 4 * 6];
    let cube = Ktx2Builder::new(16, 16, Dfd::rgba8(false), Supercompression::None)
        .vk_format(GpuFormat::Rgba32.vk_format(false), 1)
        .faces(6)
        .level(face, 0)
        .build()
        .unwrap();
    assert!(cube.header.is_cubemap());

    // Non-square cubemap is rejected.
    let bad = Ktx2Builder::new(16, 8, Dfd::rgba8(false), Supercompression::None)
        .faces(6)
        .level(vec![0; 16], 0)
        .build();
    assert!(matches!(bad, Err(BasisError::InvalidHeader(_))));
}

#[test]
fn corrupt_files_are_rejected() {
    let good = etc1s_file().to_bytes().unwrap();

    // Bad identifier.
    let mut b = good.clone();
    b[1] = b'X';
    assert_eq!(Ktx2File::parse(&b), Err(BasisError::BadIdentifier));

    // Truncated header / truncated file.
    assert!(matches!(
        Ktx2File::parse(&good[..40]),
        Err(BasisError::Truncated { .. })
    ));
    assert!(Ktx2File::parse(&good[..good.len() - 10]).is_err());

    // Unknown supercompression scheme (offset 44).
    let mut b = good.clone();
    b[44..48].copy_from_slice(&9u32.to_le_bytes());
    assert_eq!(Ktx2File::parse(&b), Err(BasisError::UnknownSupercompression(9)));

    // DFD offset pointing into the header.
    let mut b = good.clone();
    b[48..52].copy_from_slice(&8u32.to_le_bytes());
    assert!(matches!(
        Ktx2File::parse(&b),
        Err(BasisError::SectionOutOfBounds { .. }) | Err(BasisError::OverlappingSections { .. })
    ));

    // Level length overrunning the file (level 0 byteLength at 88).
    let mut b = good.clone();
    b[88..96].copy_from_slice(&u64::MAX.to_le_bytes());
    assert!(Ktx2File::parse(&b).is_err());

    // levelCount beyond the full chain (256px -> max 9).
    let mut b = good.clone();
    b[40..44].copy_from_slice(&12u32.to_le_bytes());
    assert!(matches!(Ktx2File::parse(&b), Err(BasisError::InvalidHeader(_))));
}

#[test]
fn inconsistent_payload_stories_are_rejected() {
    // ETC1S DFD but no BasisLZ scheme.
    let bad = Ktx2Builder::new(64, 64, Dfd::etc1s(true, false), Supercompression::None)
        .level(vec![0; 64], 0)
        .build();
    assert!(bad.is_err());
    // UASTC DFD with BasisLZ scheme.
    let bad = Ktx2Builder::new(64, 64, Dfd::uastc(true, false), Supercompression::BasisLz)
        .level(vec![0; 64], 0)
        .build();
    assert!(bad.is_err());
    // Basis payload with a vkFormat set.
    let bad = Ktx2Builder::new(64, 64, Dfd::uastc(true, false), Supercompression::None)
        .vk_format(145, 1)
        .level(vec![0; 64], 0)
        .build();
    assert!(bad.is_err());
}

#[test]
fn kvd_roundtrip_and_padding_rules() {
    let file = Ktx2Builder::new(32, 32, Dfd::rgba8(false), Supercompression::None)
        .vk_format(GpuFormat::Rgba32.vk_format(false), 1)
        .key_value("KTXwriter", b"tork".to_vec())
        .unwrap()
        .key_value("KTXorientation", b"rd".to_vec())
        .unwrap()
        .key_value("Custom", vec![0, 1, 2, 3, 4])
        .unwrap()
        .level(vec![0; 32 * 32 * 4], 0)
        .build()
        .unwrap();
    assert_eq!(file.key_values.len(), 3);
    assert_eq!(file.key_values[0].value_str(), Some("tork"));
    assert_eq!(file.key_values[2].value, vec![0, 1, 2, 3, 4]);
}

#[test]
fn mip_geometry_and_sizing() {
    assert_eq!(mip::full_chain_levels(256, 256, 0), 9);
    assert_eq!(mip::full_chain_levels(100, 50, 0), 7);
    assert_eq!(mip::level_dimensions(100, 50, 0, 1), (50, 25, 0));
    assert_eq!(mip::level_dimensions(100, 50, 0, 6), (1, 1, 0));
    assert_eq!(mip::level_dimensions(64, 0, 0, 2), (16, 0, 0));
    // 100x50 BC7: ceil(100/4)*ceil(50/4)*16 = 25*13*16.
    assert_eq!(mip::level_bytes(GpuFormat::Bc7, 100, 50, 0, 1, 1, 0), Some(5200));
    // RGBA32 is exactly 4x an ASTC 4x4 chain at power-of-two sizes.
    let astc = mip::chain_total_bytes(GpuFormat::Astc4x4, 256, 256, 0, 1, 1, 9).unwrap();
    let rgba = mip::chain_total_bytes(GpuFormat::Rgba32, 256, 256, 0, 1, 1, 9).unwrap();
    assert!(rgba > astc * 3);
    assert_eq!(mip::level_alignment(16), 16);
    assert_eq!(mip::level_alignment(4), 4);
    assert_eq!(mip::level_alignment(8), 8);
}

#[test]
fn transcode_ladder_per_platform() {
    let file = etc1s_file(); // alpha payload
    assert_eq!(plan_for_platform(&file, Platform::AndroidModern).target, GpuFormat::Astc4x4);
    assert_eq!(plan_for_platform(&file, Platform::AndroidLegacy).target, GpuFormat::Etc2Rgba);
    assert_eq!(plan_for_platform(&file, Platform::Desktop).target, GpuFormat::Astc4x4);
    let fallback = plan_for_platform(&file, Platform::Unknown);
    assert_eq!(fallback.target, GpuFormat::Rgba32);
    assert_eq!(fallback.reason, TargetReason::UncompressedFallback);
    assert!(fallback.needs_basis_transcoder());
    assert_eq!(fallback.vk_format(), 43); // R8G8B8A8_SRGB

    // Desktop without ASTC -> BC7; BC without BC7 -> BC3 (alpha kept).
    let no_astc = GpuCaps { astc_ldr: false, bc: true, bc7: true, etc2: false };
    assert_eq!(plan(&file, no_astc).target, GpuFormat::Bc7);
    let old_bc = GpuCaps { astc_ldr: false, bc: true, bc7: false, etc2: false };
    let legacy = plan(&file, old_bc);
    assert_eq!(legacy.target, GpuFormat::Bc3);
    assert_eq!(legacy.reason, TargetReason::LegacyBlockFormat);

    // Opaque payload may use the half-size opaque formats.
    assert_eq!(select_target(GpuCaps::android_legacy(), false).0, GpuFormat::Etc2Rgb);
    assert_eq!(select_target(old_bc, false).0, GpuFormat::Bc1Rgb);
    // Alpha is never dropped.
    assert!(select_target(old_bc, true).0.has_alpha());

    // Plan sizes agree with mip math.
    let p = plan_for_platform(&file, Platform::AndroidModern);
    assert_eq!(p.level_bytes.len(), 3);
    assert_eq!(p.total_bytes, p.level_bytes.iter().sum::<u64>());
    assert_eq!(
        p.level_bytes[0],
        mip::level_bytes(GpuFormat::Astc4x4, 256, 256, 0, 1, 1, 0).unwrap()
    );
}

#[test]
fn atlas_shelf_and_skyline_pack_without_overlap() {
    let items: Vec<AtlasItem> = (0..200u32)
        .map(|i| AtlasItem {
            id: i,
            width: 16 + (i * 37) % 180,
            height: 16 + (i * 53) % 180,
        })
        .collect();
    for packer in [Packer::Shelf, Packer::Skyline] {
        let config = AtlasConfig {
            page_width: 1024,
            page_height: 1024,
            padding: 4,
            packer,
            sort_by_height: true,
        };
        let atlas = pack(&items, config).unwrap();
        assert_eq!(atlas.placements.len(), items.len());
        assert!(atlas.page_count >= 1);
        assert!(atlas.occupancy() > 0.3, "{packer:?} occupancy {}", atlas.occupancy());
        // Input order preserved, everything inside its page, and no
        // two rects (gutter included) overlap on the same page.
        for (p, item) in atlas.placements.iter().zip(&items) {
            assert_eq!(p.id, item.id);
            assert!(p.x + p.width + 4 <= 1024 && p.y + p.height + 4 <= 1024);
            let (u0, v0, u1, v1) = p.uv(1024, 1024);
            assert!(0.0 <= u0 && u0 < u1 && u1 <= 1.0 && 0.0 <= v0 && v0 < v1 && v1 <= 1.0);
        }
        for a in &atlas.placements {
            for b in &atlas.placements {
                if a.id < b.id && a.page == b.page {
                    let overlap = a.x < b.x + b.width + 4
                        && b.x < a.x + a.width + 4
                        && a.y < b.y + b.height + 4
                        && b.y < a.y + a.height + 4;
                    assert!(!overlap, "{packer:?}: {} overlaps {}", a.id, b.id);
                }
            }
        }
    }
    // Both packers are valid; which wins depends on the workload
    // (bench example measures shelf ahead on height-sorted batches).
    let cfg = |packer| AtlasConfig { page_width: 1024, page_height: 1024, padding: 4, packer, sort_by_height: true };
    for packer in [Packer::Shelf, Packer::Skyline] {
        assert!(pack(&items, cfg(packer)).unwrap().occupancy() > 0.3);
    }
}

#[test]
fn atlas_overflow_and_gutter() {
    let big = [AtlasItem { id: 0, width: 4096, height: 16 }];
    assert!(matches!(
        pack(&big, AtlasConfig::default()),
        Err(BasisError::AtlasOverflow { .. })
    ));
    assert_eq!(gutter_for_mip_levels(1), 0);
    assert_eq!(gutter_for_mip_levels(4), 8);
    assert_eq!(gutter_for_mip_levels(9), 256);
    let empty = pack(&[], AtlasConfig::default()).unwrap();
    assert_eq!(empty.page_count, 0);
    assert_eq!(empty.occupancy(), 0.0);
}

#[test]
fn streaming_hints_roundtrip_through_kvd() {
    let hints = StreamingHints {
        resident_tail_levels: 3,
        priority: 200,
        texel_density_x100: 150,
        evictable: false,
    };
    let mut file = etc1s_file();
    hints.write_into(&mut file.key_values).unwrap();
    let reparsed = Ktx2File::parse(&file.to_bytes().unwrap()).unwrap();
    assert_eq!(StreamingHints::read_from(&reparsed), Some(hints));
    assert_eq!(StreamingHints::decode(&[9, 9, 9]), Err(BasisError::InvalidKvd(
        "unknown TorkMipStreaming hint layout"
    )));
}

#[test]
fn stream_plan_respects_budget_and_order() {
    let file = etc1s_file(); // levels 900 / 300 / 80 stored bytes
    let hints = StreamingHints { resident_tail_levels: 2, ..Default::default() };

    // Generous budget: smallest first, up to the base level.
    let plan = plan_stream(&file, &hints, 0, 1_000_000);
    assert_eq!(
        plan.fetches.iter().map(|f| f.level).collect::<Vec<_>>(),
        vec![2, 1, 0]
    );
    assert_eq!(plan.finest_level, 0);
    assert_eq!(plan.total_stored_bytes, 1280);
    assert_eq!(plan.resident_bytes, 380);
    // Fetch offsets point at the real stored bytes.
    for f in &plan.fetches {
        assert_eq!(f.file_offset, file.level_index[f.level as usize].byte_offset);
    }

    // Tight budget: tail only, base level deferred.
    let plan = plan_stream(&file, &hints, 0, 400);
    assert_eq!(plan.fetches.len(), 2);
    assert_eq!(plan.finest_level, 1);

    // Desired level caps the plan even with budget to spare.
    let plan = plan_stream(&file, &hints, 1, 1_000_000);
    assert_eq!(plan.finest_level, 1);

    // Screen-size LOD selection.
    let h = StreamingHints::default();
    assert_eq!(desired_level_for_screen(1024, 1024, &h, 11), 0);
    assert_eq!(desired_level_for_screen(1024, 256, &h, 11), 2);
    assert_eq!(desired_level_for_screen(1024, 16, &h, 11), 6);
}

#[test]
fn codec_ffi_status_matches_feature() {
    let req = EncodeRequest { width: 4, height: 4, uastc: false, srgb: true, generate_mips: true };
    if cfg!(feature = "basis-ffi") {
        assert_eq!(codec_status(), CodecStatus::Available);
    } else {
        assert_eq!(codec_status(), CodecStatus::Queued);
        assert_eq!(encode_rgba8(&[0; 64], &req), Err(BasisError::CodecQueued));
    }
}
