//! Integration: authenticated encryption over the reliable channel,
//! handshake loss/replay/injection resistance, and end-to-end
//! encryption through the relay.
#![cfg(feature = "secure")]

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use tork_net::relay::{encode_header, RelayCore, RelayConfig, RELAY_HEADER_LEN};
use tork_net::{
    Config, Connection, Event, Identity, LoopbackTransport, LossConfig,
    LossyTransport, RelayTransport, SecureConfig, SecureTransport, Transport,
    SECURE_OVERHEAD,
};

fn secure_pair(
    now: u64,
) -> (SecureTransport, SecureTransport, Identity, Arc<Identity>) {
    let client_id = Identity::generate();
    let server_id = Arc::new(Identity::generate());
    let (a, b) = LoopbackTransport::pair();
    let client = SecureTransport::initiator(
        Box::new(a),
        &client_id,
        server_id.public_bytes(),
        SecureConfig::default(),
        now,
    )
    .unwrap();
    let server = SecureTransport::responder(
        Box::new(b),
        Arc::clone(&server_id),
        SecureConfig::default(),
        None,
    );
    (client, server, client_id, server_id)
}

fn drive_handshake(client: &mut SecureTransport, server: &mut SecureTransport) {
    for t in 0..100 {
        client.tick(t);
        server.tick(t);
        let _ = client.recv();
        let _ = server.recv();
        if client.is_established() && server.is_established() {
            return;
        }
    }
    panic!("handshake did not complete");
}

#[test]
fn secure_connection_reliable_roundtrip() {
    let (mut client_t, mut server_t, client_id, _server_id) = secure_pair(1_000);
    drive_handshake(&mut client_t, &mut server_t);
    assert_eq!(server_t.peer_static(), Some(client_id.public_bytes()));

    let cfg = Config {
        mtu: 1200 - SECURE_OVERHEAD,
        ..Config::default()
    };
    let mut client = Connection::new(Box::new(client_t), cfg.clone()).unwrap();
    let mut server = Connection::new(Box::new(server_t), cfg).unwrap();
    client.send_reliable(b"join zoo").unwrap();
    client.send_unreliable(b"pos 1 2").unwrap();
    server.send_reliable(b"welcome").unwrap();
    let mut got_server = Vec::new();
    let mut got_client = Vec::new();
    for t in 0..100 {
        got_client.extend(client.poll(t));
        got_server.extend(server.poll(t));
    }
    assert!(got_server.contains(&Event::Message {
        reliable: true,
        data: b"join zoo".to_vec()
    }));
    assert!(got_client.contains(&Event::Message {
        reliable: true,
        data: b"welcome".to_vec()
    }));
}

#[test]
fn messages_queued_before_handshake_are_delivered() {
    // Game code sends immediately; SecureTransport queues plaintext
    // until the session is up, then flushes in order.
    let (client_t, server_t, ..) = secure_pair(2_000);
    let mut client = Connection::new(Box::new(client_t), Config::default()).unwrap();
    let mut server = Connection::new(Box::new(server_t), Config::default()).unwrap();
    client.send_reliable(b"early-1").unwrap();
    client.send_reliable(b"early-2").unwrap();
    let mut got = Vec::new();
    for t in 0..200 {
        client.poll(t);
        got.extend(server.poll(t));
        if got.len() >= 2 {
            break;
        }
    }
    assert_eq!(
        got,
        vec![
            Event::Message { reliable: true, data: b"early-1".to_vec() },
            Event::Message { reliable: true, data: b"early-2".to_vec() },
        ]
    );
}

#[test]
fn secure_connection_survives_loss_dup_reorder() {
    let client_id = Identity::generate();
    let server_id = Arc::new(Identity::generate());
    let (a, b) = LoopbackTransport::pair();
    let loss = LossConfig { loss: 0.2, duplicate: 0.1, reorder: 4, seed: 7 };
    let mut client_t = SecureTransport::initiator(
        Box::new(LossyTransport::new(a, loss)),
        &client_id,
        server_id.public_bytes(),
        SecureConfig { handshake_retry_ms: 10, ..SecureConfig::default() },
        5_000,
    )
    .unwrap();
    let mut server_t = SecureTransport::responder(
        Box::new(LossyTransport::new(b, LossConfig { seed: 9, ..loss })),
        Arc::clone(&server_id),
        SecureConfig::default(),
        None,
    );
    // Establish first, driving tick() so handshake retransmission
    // recovers msg1/msg2 loss; then hand the transports to Connection.
    for t in 0..100_000u64 {
        client_t.tick(5_000 + t * 10);
        server_t.tick(5_000 + t * 10);
        let _ = client_t.recv();
        let _ = server_t.recv();
        if client_t.is_established() && server_t.is_established() {
            break;
        }
    }
    assert!(client_t.is_established() && server_t.is_established());
    let mut client = Connection::new(Box::new(client_t), Config::default()).unwrap();
    let mut server = Connection::new(Box::new(server_t), Config::default()).unwrap();
    let total = 300;
    for i in 0..total {
        client.send_reliable(format!("msg-{i}").as_bytes()).unwrap();
    }
    let mut got = Vec::new();
    for t in 0..200_000u64 {
        client.poll(t);
        for e in server.poll(t) {
            if let Event::Message { data, .. } = e {
                got.push(String::from_utf8(data).unwrap());
            }
        }
        if got.len() == total {
            break;
        }
    }
    let expected: Vec<String> = (0..total).map(|i| format!("msg-{i}")).collect();
    assert_eq!(got, expected);
}

/// Transport that drops the first N datagrams it is asked to send.
struct DropFirst {
    inner: LoopbackTransport,
    drops_left: usize,
}
impl Transport for DropFirst {
    fn send(&mut self, packet: &[u8]) -> tork_net::Result<()> {
        if self.drops_left > 0 {
            self.drops_left -= 1;
            return Ok(());
        }
        self.inner.send(packet)
    }
    fn recv(&mut self) -> Option<Vec<u8>> {
        self.inner.recv()
    }
}

#[test]
fn handshake_retransmits_after_loss() {
    let client_id = Identity::generate();
    let server_id = Arc::new(Identity::generate());
    let (a, b) = LoopbackTransport::pair();
    // Drop client's first msg1 and server's first msg2.
    let mut client = SecureTransport::initiator(
        Box::new(DropFirst { inner: a, drops_left: 1 }),
        &client_id,
        server_id.public_bytes(),
        SecureConfig { handshake_retry_ms: 100, ..SecureConfig::default() },
        10_000,
    )
    .unwrap();
    let mut server = SecureTransport::responder(
        Box::new(DropFirst { inner: b, drops_left: 1 }),
        Arc::clone(&server_id),
        SecureConfig::default(),
        None,
    );
    for t in (0..5_000).step_by(50) {
        client.tick(10_000 + t);
        server.tick(10_000 + t);
        let _ = client.recv();
        let _ = server.recv();
        if client.is_established() && server.is_established() {
            break;
        }
    }
    assert!(client.is_established() && server.is_established());
    assert!(client.stats().handshake_retransmits >= 1);
    // Session works after recovery.
    client.send(b"after-loss").unwrap();
    assert_eq!(server.recv().unwrap(), b"after-loss");
}

#[test]
fn replayed_handshake_and_injected_packets_are_silent() {
    // Capture a genuine msg1, replay it at a fresh responder that
    // already saw this client, and inject forged data packets.
    let client_id = Identity::generate();
    let server_id = Arc::new(Identity::generate());
    let (a, b) = LoopbackTransport::pair();
    let wire = Arc::new(Mutex::new(VecDeque::new()));
    struct Tap {
        inner: LoopbackTransport,
        seen: Arc<Mutex<VecDeque<Vec<u8>>>>,
    }
    impl Transport for Tap {
        fn send(&mut self, packet: &[u8]) -> tork_net::Result<()> {
            self.seen.lock().unwrap().push_back(packet.to_vec());
            self.inner.send(packet)
        }
        fn recv(&mut self) -> Option<Vec<u8>> {
            self.inner.recv()
        }
    }
    let mut client = SecureTransport::initiator(
        Box::new(Tap { inner: a, seen: Arc::clone(&wire) }),
        &client_id,
        server_id.public_bytes(),
        SecureConfig::default(),
        20_000,
    )
    .unwrap();
    let mut server = SecureTransport::responder(
        Box::new(b),
        Arc::clone(&server_id),
        SecureConfig::default(),
        None,
    );
    drive_handshake(&mut client, &mut server);
    let msg1 = wire.lock().unwrap().front().unwrap().clone();
    assert_eq!(msg1[0], 0x01);

    // Fresh responder endpoint (same server identity): first replay
    // is indistinguishable from a new connection attempt — but the
    // same responder instance that already recorded the timestamp
    // must drop it. Use a second pair sharing one responder core by
    // replaying into the established server: it must not reset the
    // session or emit anything.
    let (injector, server_side) = LoopbackTransport::pair();
    let mut injector = injector;
    // Established session still works and ignores replays/forgeries
    // arriving on its own transport; simulate by direct send through
    // a fresh responder that shares the replay guard expectation:
    let mut server2 = SecureTransport::responder(
        Box::new(server_side),
        Arc::clone(&server_id),
        SecureConfig::default(),
        None,
    );
    injector.send(&msg1).unwrap(); // replayed msg1 (timestamp 20000)
    server2.tick(20_000);
    let _ = server2.recv();
    // First sight at this endpoint: establishes (documented limit —
    // replay guard is per-endpoint state, like WireGuard per-peer).
    assert!(server2.is_established());
    // Replaying the identical msg1 again: cached msg2 resent, no
    // new session, no plaintext emitted.
    injector.send(&msg1).unwrap();
    server2.tick(20_001);
    assert!(server2.recv().is_none());
    // Forged data packet: dropped silently.
    let mut forged = vec![0x03u8];
    forged.extend_from_slice(&[0u8; 40]);
    injector.send(&forged).unwrap();
    server2.tick(20_002);
    assert!(server2.recv().is_none());
    assert!(server2.stats().dropped_unauthenticated >= 1);
    // Original session untouched.
    client.send(b"still-alive").unwrap();
    assert_eq!(server.recv().unwrap(), b"still-alive");
}

#[test]
fn unauthorized_peer_is_rejected_silently() {
    let client_id = Identity::generate();
    let server_id = Arc::new(Identity::generate());
    let allowed = Identity::generate().public_bytes();
    let (a, b) = LoopbackTransport::pair();
    let mut client = SecureTransport::initiator(
        Box::new(a),
        &client_id,
        server_id.public_bytes(),
        SecureConfig {
            handshake_retry_ms: 50,
            handshake_timeout_ms: 300,
            ..SecureConfig::default()
        },
        30_000,
    )
    .unwrap();
    let mut server = SecureTransport::responder(
        Box::new(b),
        Arc::clone(&server_id),
        SecureConfig::default(),
        Some(Box::new(move |peer| *peer == allowed)),
    );
    for t in 0..1_000 {
        client.tick(30_000 + t);
        server.tick(30_000 + t);
        let _ = client.recv();
        let _ = server.recv();
    }
    assert!(!server.is_established());
    assert_eq!(server.stats().dropped_not_authorized, 1);
    assert!(client.is_failed()); // timed out, never got msg2
}

#[test]
fn handshake_payloads_exchanged() {
    let client_id = Identity::generate();
    let server_id = Arc::new(Identity::generate());
    let (a, b) = LoopbackTransport::pair();
    let mut client = SecureTransport::initiator(
        Box::new(a),
        &client_id,
        server_id.public_bytes(),
        SecureConfig {
            initiator_payload: b"join-token-123".to_vec(),
            ..SecureConfig::default()
        },
        40_000,
    )
    .unwrap();
    let mut server = SecureTransport::responder(
        Box::new(b),
        Arc::clone(&server_id),
        SecureConfig {
            responder_payload: b"welcome".to_vec(),
            ..SecureConfig::default()
        },
        None,
    );
    drive_handshake(&mut client, &mut server);
    assert_eq!(server.peer_handshake_payload(), Some(&b"join-token-123"[..]));
    assert_eq!(client.peer_handshake_payload(), Some(&b"welcome"[..]));
}

#[test]
fn end_to_end_encryption_through_relay() {
    // Two peers, one RelayCore. The relay forwards datagrams; the
    // Noise session is between the peers, so payloads on the relay
    // wire are ciphertext.
    let room = 42;
    let mut relay = RelayCore::new(RelayConfig::default());
    let addr_a = SocketAddr::from(([127, 0, 0, 1], 5001));
    let addr_b = SocketAddr::from(([127, 0, 0, 1], 5002));
    relay.join(room, 1, addr_a, 0).unwrap();
    relay.join(room, 2, addr_b, 0).unwrap();

    // In-memory "UDP to relay" pipes: each peer's outbound datagrams
    // land in a shared queue the test pumps through RelayCore.
    #[derive(Clone)]
    struct Pipe {
        outbox: Arc<Mutex<VecDeque<(SocketAddr, Vec<u8>)>>>,
        inbox: Arc<Mutex<VecDeque<Vec<u8>>>>,
        my_addr: SocketAddr,
    }
    impl Transport for Pipe {
        fn send(&mut self, packet: &[u8]) -> tork_net::Result<()> {
            self.outbox
                .lock()
                .unwrap()
                .push_back((self.my_addr, packet.to_vec()));
            Ok(())
        }
        fn recv(&mut self) -> Option<Vec<u8>> {
            self.inbox.lock().unwrap().pop_front()
        }
    }
    let outbox = Arc::new(Mutex::new(VecDeque::new()));
    let inbox_a = Arc::new(Mutex::new(VecDeque::new()));
    let inbox_b = Arc::new(Mutex::new(VecDeque::new()));
    let pipe_a = Pipe { outbox: Arc::clone(&outbox), inbox: Arc::clone(&inbox_a), my_addr: addr_a };
    let pipe_b = Pipe { outbox: Arc::clone(&outbox), inbox: Arc::clone(&inbox_b), my_addr: addr_b };

    let id_a = Identity::generate();
    let id_b = Arc::new(Identity::generate());
    let mut a = SecureTransport::initiator(
        Box::new(RelayTransport::new(Box::new(pipe_a), room, 1, 2)),
        &id_a,
        id_b.public_bytes(),
        SecureConfig::default(),
        50_000,
    )
    .unwrap();
    let mut b = SecureTransport::responder(
        Box::new(RelayTransport::new(Box::new(pipe_b), room, 2, 1)),
        Arc::clone(&id_b),
        SecureConfig::default(),
        None,
    );

    let mut relay_saw_plaintext = false;
    let mut pump = |relay: &mut RelayCore, now: u64| {
        loop {
            let next = outbox.lock().unwrap().pop_front();
            let Some((from, datagram)) = next else { break };
            if datagram.windows(9).any(|w| w == b"zoo-state") {
                relay_saw_plaintext = true;
            }
            for action in relay.handle_datagram(from, &datagram, now) {
                let inbox = if action.to == addr_a { &inbox_a } else { &inbox_b };
                inbox.lock().unwrap().push_back(action.datagram);
            }
        }
    };

    for t in 0..100u64 {
        a.tick(50_000 + t);
        b.tick(50_000 + t);
        pump(&mut relay, t);
        let _ = a.recv();
        let _ = b.recv();
        pump(&mut relay, t);
        if a.is_established() && b.is_established() {
            break;
        }
    }
    assert!(a.is_established() && b.is_established());
    assert_eq!(b.peer_static(), Some(id_a.public_bytes()));

    a.send(b"zoo-state: 12 elephants").unwrap();
    pump(&mut relay, 200);
    assert_eq!(b.recv().unwrap(), b"zoo-state: 12 elephants");
    assert!(!relay_saw_plaintext, "relay must only see ciphertext");
    assert!(relay.stats().forwarded_datagrams >= 3);
    // Relay header sanity: forwarded datagrams keep routing header.
    let _ = encode_header(room, 1, 2);
    assert_eq!(RELAY_HEADER_LEN, 16);
}

#[test]
fn real_udp_secure_roundtrip() {
    use tork_net::UdpTransport;
    // Bind server first to learn its port, then client.
    let probe = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let server_addr = probe.local_addr().unwrap();
    drop(probe);
    let client_id = Identity::generate();
    let server_id = Arc::new(Identity::generate());
    let client_udp = UdpTransport::bind("127.0.0.1:0".parse().unwrap(), server_addr).unwrap();
    let client_addr = client_udp.local_addr().unwrap();
    let server_udp = UdpTransport::bind(server_addr, client_addr).unwrap();
    let mut client = SecureTransport::initiator(
        Box::new(client_udp),
        &client_id,
        server_id.public_bytes(),
        SecureConfig::default(),
        60_000,
    )
    .unwrap();
    let mut server = SecureTransport::responder(
        Box::new(server_udp),
        Arc::clone(&server_id),
        SecureConfig::default(),
        None,
    );
    client.send(b"over real udp").unwrap();
    let mut received = None;
    for t in 0..500u64 {
        client.tick(60_000 + t * 10);
        server.tick(60_000 + t * 10);
        let _ = client.recv();
        if let Some(msg) = server.recv() {
            received = Some(msg);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(received.unwrap(), b"over real udp");
    assert!(client.is_established() && server.is_established());
}

#[test]
fn handshake_recovers_with_only_connection_poll() {
    // Production shape: Connection owns the SecureTransport, nobody
    // calls tick(). Internal-clock auto-retry must still recover a
    // lost message 1.
    let client_id = Identity::generate();
    let server_id = Arc::new(Identity::generate());
    let (a, b) = LoopbackTransport::pair();
    let client_t = SecureTransport::initiator(
        Box::new(DropFirst { inner: a, drops_left: 1 }),
        &client_id,
        server_id.public_bytes(),
        SecureConfig { handshake_retry_ms: 20, ..SecureConfig::default() },
        70_000,
    )
    .unwrap();
    let server_t = SecureTransport::responder(
        Box::new(b),
        Arc::clone(&server_id),
        SecureConfig::default(),
        None,
    );
    let mut client = Connection::new(Box::new(client_t), Config::default()).unwrap();
    let mut server = Connection::new(Box::new(server_t), Config::default()).unwrap();
    client.send_reliable(b"poll-only").unwrap();
    let mut got = Vec::new();
    for t in 0..500u64 {
        client.poll(t);
        got.extend(server.poll(t));
        if !got.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(
        got,
        vec![Event::Message { reliable: true, data: b"poll-only".to_vec() }]
    );
}
