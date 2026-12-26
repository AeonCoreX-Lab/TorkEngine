//! Bench: loopback throughput for reliable/unreliable channels, with and
//! without simulated loss, plus large fragmented messages.
//! Run: cargo run --release --example bench
//!
//! Note: loopback has zero latency, so these numbers measure this crate's
//! processing cost (encode/ack/reassembly), not a real network. Simulated
//! time advances 1 ms per poll round so RTO/congestion behave realistically.

use std::time::Instant;
use tork_net::{Config, Connection, Event, LoopbackTransport, LossConfig, LossyTransport};

fn run(label: &str, reliable: bool, count: usize, size: usize, loss: f64) {
    let (a, b) = LoopbackTransport::pair();
    let cfg = LossConfig {
        loss,
        duplicate: 0.0,
        reorder: 0,
        seed: 4242,
    };
    let mut a = Connection::new(
        Box::new(LossyTransport::new(a, cfg)),
        Config::default(),
    )
    .unwrap();
    let mut b = Connection::new(
        Box::new(LossyTransport::new(
            b,
            LossConfig {
                seed: 999,
                ..cfg
            },
        )),
        Config::default(),
    )
    .unwrap();
    let payload = vec![0xABu8; size];
    for _ in 0..count {
        if reliable {
            a.send_reliable(&payload).unwrap();
        } else {
            a.send_unreliable(&payload).unwrap();
        }
    }
    let start = Instant::now();
    let mut delivered = 0usize;
    let mut now = 0u64;
    // Unreliable under loss will never deliver everything: cap the rounds.
    let max_rounds = if reliable { 1_000_000 } else { 10_000 };
    for _ in 0..max_rounds {
        a.poll(now);
        for e in b.poll(now) {
            if let Event::Message { .. } = e {
                delivered += 1;
            }
        }
        if delivered >= count {
            break;
        }
        now += 1;
    }
    let elapsed = start.elapsed().as_secs_f64();
    let mib = (delivered * size) as f64 / (1024.0 * 1024.0);
    println!(
        "{label:<38} delivered={delivered}/{count} {elapsed:.3}s \
         {:.0} msg/s {:.1} MiB/s retransmits={} cwnd={}",
        delivered as f64 / elapsed,
        mib / elapsed,
        a.stats().retransmissions,
        a.congestion_window(),
    );
}

fn main() {
    run("reliable 256B x20000, no loss", true, 20_000, 256, 0.0);
    run("unreliable 256B x20000, no loss", false, 20_000, 256, 0.0);
    run("reliable 256B x20000, 10% loss", true, 20_000, 256, 0.10);
    run("reliable 256B x5000, 30% loss", true, 5_000, 256, 0.30);
    run("reliable 64KiB x100 fragmented", true, 100, 64 * 1024, 0.0);
    run("reliable 1MiB x10 fragmented", true, 10, 1024 * 1024, 0.0);
}
