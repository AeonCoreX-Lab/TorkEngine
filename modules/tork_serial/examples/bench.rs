//! Bench: FlatBuffers (shipped) vs Cap'n Proto (evaluation) for
//! entity-state saves/replication. Same logical data both sides.
//!
//! Run: cargo run --release --features capnp-eval --example bench
//!
//! Read paths are the honest zero-copy ones: FlatBuffers verifies
//! the whole buffer then iterates views; Cap'n Proto parses the
//! segment table then iterates readers (its traversal limit is the
//! safety check — there is no separate verify pass). Both checksums
//! must agree or the bench aborts.

use std::hint::black_box;
use std::time::{Duration, Instant};

use tork_serial::capnp_eval::{encode_capnp, encode_capnp_packed, traverse_capnp, CapnpEncoder};
use tork_serial::{Encoder, EntityState, Quat, SaveData, SaveView, Vec3};

fn sample(n: usize) -> SaveData {
    let entities = (0..n)
        .map(|i| EntityState {
            id: i as u64 * 7 + 1,
            position: Vec3::new(i as f32 * 0.5, -(i as f32), 3.25),
            rotation: Quat::new(0.0, 0.5, 0.5, 0.707_106_8),
            health: if i % 3 == 0 { 100.0 } else { 42.5 },
            name: format!("entity-{i}"),
        })
        .collect();
    SaveData::new(123_456, entities)
}

fn best_of(runs: usize, mut f: impl FnMut()) -> Duration {
    let mut best = Duration::MAX;
    for _ in 0..runs {
        let t = Instant::now();
        f();
        best = best.min(t.elapsed());
    }
    best
}

fn report(label: &str, n: usize, bytes: usize, encode: Duration, decode: Duration) {
    println!(
        "{label:<22} bytes={bytes:>8} ({:.1}/entity)  encode={:>8.1} us ({:>6.0}k ent/s)  decode+traverse={:>8.1} us ({:>6.0}k ent/s)",
        bytes as f64 / n as f64,
        encode.as_secs_f64() * 1e6,
        n as f64 / encode.as_secs_f64() / 1e3,
        decode.as_secs_f64() * 1e6,
        n as f64 / decode.as_secs_f64() / 1e3,
    );
}

fn main() {
    for &n in &[100usize, 10_000] {
        let save = sample(n);
        println!("--- {n} entities ---");

        // FlatBuffers, reusable encoder (replication hot path).
        let mut enc = Encoder::new();
        let fb_bytes = enc.encode(&save).to_vec();
        let fb_encode = best_of(7, || {
            black_box(enc.encode(black_box(&save)).len());
        });
        let fb_checksum = {
            let view = SaveView::parse(&fb_bytes).unwrap();
            view.tick() as f64
                + view
                    .entities()
                    .map(|e| e.id() as f64 + e.health() as f64 + e.name().len() as f64)
                    .sum::<f64>()
        };
        let fb_decode = best_of(7, || {
            let view = SaveView::parse(black_box(&fb_bytes)).unwrap();
            let sum: f64 = view
                .entities()
                .map(|e| e.id() as f64 + e.health() as f64 + e.name().len() as f64)
                .sum();
            black_box(sum);
        });
        report("flatbuffers", n, fb_bytes.len(), fb_encode, fb_decode);
        // Trusted-buffer path (own server / CRC-checked container):
        // no verification pass, like Cap'n Proto's reader.
        let fb_decode_unchecked = best_of(7, || {
            let view = unsafe { SaveView::parse_unchecked(black_box(&fb_bytes)) }.unwrap();
            let sum: f64 = view
                .entities()
                .map(|e| e.id() as f64 + e.health() as f64 + e.name().len() as f64)
                .sum();
            black_box(sum);
        });
        println!(
            "{:<22} decode+traverse unchecked={:>8.1} us ({:>6.0}k ent/s)",
            "flatbuffers",
            fb_decode_unchecked.as_secs_f64() * 1e6,
            n as f64 / fb_decode_unchecked.as_secs_f64() / 1e3,
        );

        // Cap'n Proto, standard message.
        let mut cp_enc = CapnpEncoder::new();
        let cp_bytes = cp_enc.encode(&save);
        // Scratch-allocator layout (one segment) differs from the
        // heap allocator's multi-segment layout; both must decode
        // to the same state.
        assert_eq!(
            tork_serial::capnp_eval::decode_capnp(&cp_bytes).unwrap(),
            tork_serial::capnp_eval::decode_capnp(&encode_capnp(&save)).unwrap()
        );
        let cp_encode = best_of(7, || {
            black_box(cp_enc.encode(black_box(&save)).len());
        });
        let (count, cp_checksum) = traverse_capnp(&cp_bytes).unwrap();
        assert_eq!(count, n);
        assert_eq!(fb_checksum, cp_checksum, "checksum mismatch between formats");
        let cp_decode = best_of(7, || {
            black_box(traverse_capnp(black_box(&cp_bytes)).unwrap());
        });
        report("capnp", n, cp_bytes.len(), cp_encode, cp_decode);

        // Cap'n Proto packed: size only (decode needs the packed
        // reader; encode cost shown for reference).
        let packed = encode_capnp_packed(&save);
        let packed_encode = best_of(7, || {
            black_box(encode_capnp_packed(black_box(&save)).len());
        });
        println!(
            "{:<22} bytes={:>8} ({:.1}/entity)  encode={:>8.1} us",
            "capnp-packed",
            packed.len(),
            packed.len() as f64 / n as f64,
            packed_encode.as_secs_f64() * 1e6,
        );
    }

    // Single-entity replication packet size.
    let one = sample(1);
    let mut enc = Encoder::new();
    println!(
        "single entity packet: flatbuffers={} B, capnp={} B, capnp-packed={} B",
        enc.encode(&one).len(),
        encode_capnp(&one).len(),
        encode_capnp_packed(&one).len(),
    );
}
