//! Bench: KTX2 parse/validate throughput, atlas packing, and
//! transcode planning. Run: `cargo run --release --example bench`.

use std::time::Instant;

use tork_basis::atlas::{pack, AtlasConfig, AtlasItem, Packer};
use tork_basis::dfd::Dfd;
use tork_basis::header::Supercompression;
use tork_basis::ktx2::{Ktx2Builder, Ktx2File};
use tork_basis::mip;
use tork_basis::sgd::{ImageDesc, Sgd};
use tork_basis::format::GpuFormat;
use tork_basis::transcode::{plan_for_platform, Platform};

fn bench<F: FnMut() -> u64>(name: &str, iters: u32, mut f: F) {
    // Warm up, then time; the returned checksum keeps the optimiser
    // from deleting the work.
    let mut sink = f();
    let start = Instant::now();
    for _ in 0..iters {
        sink = sink.wrapping_add(f());
    }
    let elapsed = start.elapsed();
    println!(
        "{name:<44} {:>8} iters  {:>9.1} us/iter  (sink {sink})",
        iters,
        elapsed.as_secs_f64() * 1e6 / iters as f64
    );
}

fn main() {
    // A 1024x1024 ETC1S texture, full 11-level chain, synthetic
    // payload sizes (~0.5 byte/texel at base, halving per level).
    let mut levels = Vec::new();
    let mut size = 512 * 1024usize;
    for _ in 0..11 {
        levels.push(vec![0x5Au8; size.max(32)]);
        size /= 4;
    }
    let sgd = Sgd {
        endpoint_count: 1024,
        selector_count: 512,
        image_descs: levels
            .iter()
            .map(|l| ImageDesc {
                image_flags: 0,
                rgb_slice_byte_offset: 0,
                rgb_slice_byte_length: l.len() as u32,
                alpha_slice_byte_offset: 0,
                alpha_slice_byte_length: 0,
            })
            .collect(),
        endpoints: vec![1; 8192],
        selectors: vec![2; 4096],
        tables: vec![3; 2048],
        extended: vec![],
    };
    let mut builder =
        Ktx2Builder::new(1024, 1024, Dfd::etc1s(true, false), Supercompression::BasisLz)
            .sgd(sgd)
            .key_value("KTXwriter", b"tork_basis bench".to_vec())
            .unwrap();
    for level in levels {
        builder = builder.level(level, 0);
    }
    let file = builder.build().unwrap();
    let bytes = file.to_bytes().unwrap();
    println!(
        "fixture: 1024x1024 ETC1S, {} levels, {} file bytes, {} stored texel bytes",
        file.header.level_count,
        bytes.len(),
        file.stored_level_bytes()
    );
    for platform in [Platform::AndroidModern, Platform::Desktop, Platform::Unknown] {
        let p = plan_for_platform(&file, platform);
        println!(
            "  transcode plan {platform:?}: {} -> {} bytes GPU-resident",
            p.target.name(),
            p.total_bytes
        );
    }
    println!(
        "  RGBA32 chain would be {} bytes (fallback cost)",
        mip::chain_total_bytes(GpuFormat::Rgba32, 1024, 1024, 0, 1, 1, 11).unwrap()
    );

    bench("ktx2 parse+validate (1024 ETC1S)", 2000, || {
        Ktx2File::parse(&bytes).unwrap().stored_level_bytes()
    });
    bench("ktx2 serialise", 2000, || file.to_bytes().unwrap().len() as u64);
    bench("transcode plan (android modern)", 100_000, || {
        plan_for_platform(&file, Platform::AndroidModern).total_bytes
    });

    let items: Vec<AtlasItem> = (0..1000u32)
        .map(|i| AtlasItem {
            id: i,
            width: 16 + (i * 37) % 240,
            height: 16 + (i * 53) % 240,
        })
        .collect();
    for packer in [Packer::Shelf, Packer::Skyline] {
        let config = AtlasConfig { packer, ..AtlasConfig::default() };
        let atlas = pack(&items, config).unwrap();
        println!(
            "atlas {packer:?}: 1000 items -> {} pages, {:.1}% occupancy",
            atlas.page_count,
            atlas.occupancy() * 100.0
        );
        bench(&format!("atlas pack 1000 items ({packer:?})"), 200, || {
            pack(&items, config).unwrap().page_count as u64
        });
    }
}
