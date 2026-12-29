use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tork_audio_spatial::snapshot::spatialize_snapshot;
use tork_audio_spatial::{Listener, SnapshotChannel, Source, SpatialGain, Vec3};

fn scene(tag: f32, count: usize) -> Vec<Source> {
    (0..count)
        .map(|i| Source {
            position: Vec3::new(tag, i as f32, -5.0),
            gain: tag,
            ..Source::default()
        })
        .collect()
}

#[test]
fn publish_acquire_latest_and_pin_is_stable() {
    let ch = SnapshotChannel::new();
    {
        let g = ch.acquire().unwrap();
        assert_eq!(g.sequence, 0);
        assert!(g.sources.is_empty());
    }
    assert_eq!(ch.publish(Listener::default(), &scene(1.0, 3)), 1);
    let pinned = ch.acquire().unwrap();
    assert_eq!(pinned.sequence, 1);
    assert_eq!(pinned.sources.len(), 3);
    // Writer keeps publishing while the reader pin is held; the
    // pinned view must not change (no tearing, no blocking).
    for tag in 2..20 {
        ch.publish(Listener::default(), &scene(tag as f32, tag));
    }
    assert_eq!(pinned.sequence, 1);
    assert!(pinned.sources.iter().all(|s| s.gain == 1.0));
    // Single-reader contract: second guard refused, not blocking.
    assert!(ch.acquire().is_none());
    drop(pinned);
    let latest = ch.acquire().unwrap();
    assert_eq!(latest.sequence, 19);
    assert_eq!(latest.sources.len(), 19);
    drop(latest);
    assert_eq!(ch.published_sequence(), 19);
}

#[test]
fn spatialize_snapshot_matches_batch_shape() {
    let ch = SnapshotChannel::new();
    let sources = vec![
        Source {
            position: Vec3::new(2.0, 0.0, 0.0),
            ..Source::default()
        },
        Source {
            position: Vec3::new(-2.0, 0.0, 0.0),
            ..Source::default()
        },
    ];
    ch.publish(Listener::default(), &sources);
    let guard = ch.acquire().unwrap();
    let mut out = [SpatialGain::default(); 2];
    assert_eq!(spatialize_snapshot(&guard, &mut out), 2);
    assert!(out[0].right > out[0].left, "right source pans right");
    assert!(out[1].left > out[1].right, "left source pans left");
}

#[test]
fn concurrent_publish_read_never_tears() {
    // Every source in a snapshot encodes the sequence in gain and
    // position.x; any torn read breaks the invariant.
    let ch = Arc::new(SnapshotChannel::new());
    let done = Arc::new(AtomicBool::new(false));
    let writer = {
        let ch = Arc::clone(&ch);
        let done = Arc::clone(&done);
        std::thread::spawn(move || {
            for seq in 1..=20_000u64 {
                let sources: Vec<Source> = (0..16)
                    .map(|_| Source {
                        position: Vec3::new(seq as f32, 0.0, -5.0),
                        gain: seq as f32,
                        ..Source::default()
                    })
                    .collect();
                ch.publish(Listener::default(), &sources);
            }
            done.store(true, Ordering::Release);
        })
    };
    let reader = {
        let ch = Arc::clone(&ch);
        let done = Arc::clone(&done);
        std::thread::spawn(move || {
            let mut last = 0u64;
            let mut reads = 0u64;
            while !done.load(Ordering::Acquire) || last < 20_000 {
                if let Some(g) = ch.acquire() {
                    if g.sequence > 0 {
                        assert_eq!(g.sources.len(), 16);
                        for s in &g.sources {
                            assert_eq!(s.gain, g.sequence as f32, "torn snapshot");
                            assert_eq!(s.position.x, g.sequence as f32);
                        }
                        assert!(g.sequence >= last, "sequence went backwards");
                        last = g.sequence;
                        reads += 1;
                    }
                }
                std::hint::spin_loop();
            }
            reads
        })
    };
    writer.join().unwrap();
    let reads = reader.join().unwrap();
    assert!(reads > 100, "reader made progress: {reads}");
    assert_eq!(ch.published_sequence(), 20_000);
}
