//! Bench: Noise IK handshake cost, AEAD seal/open throughput,
//! secure reliable-channel throughput, and relay forwarding rate.
//! Run: cargo run --release --example bench_secure
//!
//! Loopback/in-memory only: numbers are this crate's processing
//! cost on this machine, not network throughput.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;
use tork_net::noise::Handshake;
use tork_net::relay::{encode_header, RelayConfig, RelayCore};
use tork_net::session::Session;
use tork_net::{
    Config, Connection, Event, Identity, LoopbackTransport, SecureConfig,
    SecureTransport, Transport, SECURE_OVERHEAD,
};

fn session_pair() -> (Session, Session) {
    let client = Identity::generate();
    let server = Identity::generate();
    let mut i = Handshake::initiator(&client, server.public_bytes(), b"bench");
    let mut r = Handshake::responder(&server, b"bench");
    let m1 = i.write_message(&[0u8; 8]).unwrap();
    r.read_message(&m1).unwrap();
    let m2 = r.write_message(&[]).unwrap();
    i.read_message(&m2).unwrap();
    (
        Session::new(i.into_session_keys().unwrap(), 0),
        Session::new(r.into_session_keys().unwrap(), 0),
    )
}

fn bench_handshake() {
    let client = Identity::generate();
    let server = Identity::generate();
    let n = 2000;
    let start = Instant::now();
    for _ in 0..n {
        let mut i = Handshake::initiator(&client, server.public_bytes(), b"bench");
        let mut r = Handshake::responder(&server, b"bench");
        let m1 = i.write_message(&[0u8; 8]).unwrap();
        r.read_message(&m1).unwrap();
        let m2 = r.write_message(&[]).unwrap();
        i.read_message(&m2).unwrap();
        let _ = i.into_session_keys().unwrap();
        let _ = r.into_session_keys().unwrap();
    }
    let elapsed = start.elapsed().as_secs_f64();
    println!(
        "noise IK handshake (both sides) x{n:<6} {:.3}s {:>9.0} hs/s {:>7.1} us/hs",
        elapsed,
        n as f64 / elapsed,
        elapsed * 1e6 / n as f64
    );
}

fn bench_seal_open(size: usize, n: usize) {
    let (mut a, mut b) = session_pair();
    let payload = vec![0xABu8; size];
    let start = Instant::now();
    let mut sealed = Vec::with_capacity(n);
    for _ in 0..n {
        sealed.push(a.seal(&[0x03], &payload).unwrap());
    }
    let seal_elapsed = start.elapsed().as_secs_f64();
    let start = Instant::now();
    for packet in &sealed {
        let _ = b.open(&[0x03], packet).unwrap();
    }
    let open_elapsed = start.elapsed().as_secs_f64();
    let mib = (n * size) as f64 / (1024.0 * 1024.0);
    println!(
        "seal {size}B x{n:<6} {:.3}s {:>9.0} pkt/s {:>7.1} MiB/s | open {:.3}s {:>9.0} pkt/s {:>7.1} MiB/s",
        seal_elapsed,
        n as f64 / seal_elapsed,
        mib / seal_elapsed,
        open_elapsed,
        n as f64 / open_elapsed,
        mib / open_elapsed,
    );
}

fn bench_secure_connection() {
    let client_id = Identity::generate();
    let server_id = Arc::new(Identity::generate());
    let (a, b) = LoopbackTransport::pair();
    let mut client_t = SecureTransport::initiator(
        Box::new(a),
        &client_id,
        server_id.public_bytes(),
        SecureConfig::default(),
        1,
    )
    .unwrap();
    let mut server_t = SecureTransport::responder(
        Box::new(b),
        Arc::clone(&server_id),
        SecureConfig::default(),
        None,
    );
    for t in 0..100 {
        client_t.tick(t);
        server_t.tick(t);
        let _ = client_t.recv();
        let _ = server_t.recv();
    }
    assert!(client_t.is_established() && server_t.is_established());
    let cfg = Config { mtu: 1200 - SECURE_OVERHEAD, ..Config::default() };
    let mut client = Connection::new(Box::new(client_t), cfg.clone()).unwrap();
    let mut server = Connection::new(Box::new(server_t), cfg).unwrap();
    let (count, size) = (20_000usize, 256usize);
    let payload = vec![0xABu8; size];
    for _ in 0..count {
        client.send_reliable(&payload).unwrap();
    }
    let start = Instant::now();
    let mut delivered = 0usize;
    let mut now = 0u64;
    while delivered < count {
        client.poll(now);
        for e in server.poll(now) {
            if let Event::Message { .. } = e {
                delivered += 1;
            }
        }
        now += 1;
    }
    let elapsed = start.elapsed().as_secs_f64();
    println!(
        "secure reliable {size}B x{count:<6} delivered={delivered}/{count} {:.3}s {:>9.0} msg/s {:>7.1} MiB/s",
        elapsed,
        count as f64 / elapsed,
        (count * size) as f64 / (1024.0 * 1024.0) / elapsed
    );
}

fn bench_relay() {
    let cfg = RelayConfig {
        peer_bytes_per_sec: 0,
        room_bytes_per_sec: 0,
        global_bytes_per_sec: 0,
        ..RelayConfig::default()
    };
    let mut relay = RelayCore::new(cfg);
    let addr_a = SocketAddr::from(([127, 0, 0, 1], 6001));
    let addr_b = SocketAddr::from(([127, 0, 0, 1], 6002));
    relay.join(1, 1, addr_a, 0).unwrap();
    relay.join(1, 2, addr_b, 0).unwrap();
    let mut datagram = encode_header(1, 1, 2).to_vec();
    datagram.extend_from_slice(&[0xABu8; 256]);
    let n = 200_000usize;
    let start = Instant::now();
    let mut forwarded = 0usize;
    for i in 0..n {
        forwarded += relay.handle_datagram(addr_a, &datagram, i as u64).len();
    }
    let elapsed = start.elapsed().as_secs_f64();
    println!(
        "relay forward 272B x{n:<6} forwarded={forwarded} {:.3}s {:>9.0} pkt/s {:>7.1} MiB/s",
        elapsed,
        n as f64 / elapsed,
        (n * datagram.len()) as f64 / (1024.0 * 1024.0) / elapsed
    );
}

fn main() {
    bench_handshake();
    bench_seal_open(256, 50_000);
    bench_seal_open(1175, 50_000);
    bench_secure_connection();
    bench_relay();
}
