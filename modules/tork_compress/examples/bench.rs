//! Bench: 1 MiB of mixed data through both codecs — ratio and speed.
//! Run: cargo run --release --example bench

use std::time::Instant;
use tork_compress::{compress, decompress, Codec, Options};

fn sample_data(len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len);
    let mut state: u32 = 0x1234_5678;
    let mut record = 0u32;
    while out.len() < len {
        if (out.len() / 8192) % 8 != 7 {
            record += 1;
            out.extend_from_slice(
                format!(
                    "{{\"species\":\"lion\",\"id\":{record},\"speed\":{}.5,\"diet\":{{\"meat\":8.0}}}},",
                    record % 40
                )
                .as_bytes(),
            );
        } else {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            out.extend_from_slice(&state.to_le_bytes());
        }
    }
    out.truncate(len);
    out
}

fn main() {
    let data = sample_data(1024 * 1024);
    for (codec, options) in [
        (Codec::Zstd, Options::fast(Codec::Zstd)),
        (Codec::Zstd, Options::balanced(Codec::Zstd)),
        (Codec::Zstd, Options::max(Codec::Zstd)),
        (Codec::Lz4, Options::balanced(Codec::Lz4)),
    ] {
        // Best of a few runs; max level is slow enough to run once.
        let reps = if options.level >= 19 { 1 } else { 5 };
        let mut blob = Vec::new();
        let mut compress_s = f64::MAX;
        for _ in 0..reps {
            let start = Instant::now();
            blob = compress(&data, options).unwrap();
            compress_s = compress_s.min(start.elapsed().as_secs_f64());
        }
        let mut restored = Vec::new();
        let mut decompress_s = f64::MAX;
        for _ in 0..reps {
            let start = Instant::now();
            restored = decompress(&blob).unwrap();
            decompress_s = decompress_s.min(start.elapsed().as_secs_f64());
        }
        assert_eq!(restored, data);
        let mib = data.len() as f64 / (1024.0 * 1024.0);
        println!(
            "BENCH codec={} level={} in={} out={} ratio={:.3} compress_mib_s={:.1} decompress_mib_s={:.1}",
            codec.name(),
            options.level,
            data.len(),
            blob.len(),
            blob.len() as f64 / data.len() as f64,
            mib / compress_s,
            mib / decompress_s,
        );
    }
    println!("BENCH_OK");
}
