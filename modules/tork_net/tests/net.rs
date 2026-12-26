//! Integration tests: two connections talking through loopback, lossy and
//! real UDP transports. Time is simulated by advancing a manual clock, so
//! every loss scenario is deterministic.

use tork_net::{
    Config, Connection, Event, LoopbackTransport, LossConfig, LossyTransport, Transport,
    UdpTransport,
};

fn pair(cfg: Config) -> (Connection, Connection) {
    let (a, b) = LoopbackTransport::pair();
    (
        Connection::new(Box::new(a), cfg.clone()).unwrap(),
        Connection::new(Box::new(b), cfg).unwrap(),
    )
}

fn lossy_pair(loss: LossConfig, cfg: Config) -> (Connection, Connection) {
    let (a, b) = LoopbackTransport::pair();
    let a = LossyTransport::new(a, loss);
    let b = LossyTransport::new(
        b,
        LossConfig {
            seed: loss.seed ^ 0x5EED,
            ..loss
        },
    );
    (
        Connection::new(Box::new(a), cfg.clone()).unwrap(),
        Connection::new(Box::new(b), cfg).unwrap(),
    )
}

/// Poll both ends, advancing simulated time, until `done` or the step cap.
/// Returns every event each side produced: (a_events, b_events).
fn drive(
    a: &mut Connection,
    b: &mut Connection,
    step_ms: u64,
    max_steps: usize,
    mut done: impl FnMut(&[Event], &[Event]) -> bool,
) -> (Vec<Event>, Vec<Event>) {
    let mut a_events = Vec::new();
    let mut b_events = Vec::new();
    let mut now = 0u64;
    for _ in 0..max_steps {
        a_events.extend(a.poll(now));
        b_events.extend(b.poll(now));
        if done(&a_events, &b_events) {
            break;
        }
        now += step_ms;
    }
    (a_events, b_events)
}

/// Poll both ends until a's reliable packets are all acked.
fn drain_acks(a: &mut Connection, b: &mut Connection) {
    let mut now = 100_000u64;
    for _ in 0..10_000 {
        a.poll(now);
        b.poll(now);
        if a.in_flight() == 0 {
            return;
        }
        now += 10;
    }
    panic!("acks never drained, in_flight={}", a.in_flight());
}

fn messages(events: &[Event], reliable: bool) -> Vec<Vec<u8>> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::Message {
                reliable: r,
                data,
            } if *r == reliable => Some(data.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn reliable_and_unreliable_roundtrip() {
    let (mut a, mut b) = pair(Config::default());
    a.send_reliable(b"hello").unwrap();
    a.send_reliable(b"").unwrap(); // empty message is legal
    a.send_unreliable(b"pos").unwrap();
    let (_, b_events) = drive(&mut a, &mut b, 1, 100, |_, be| {
        messages(be, true).len() == 2 && messages(be, false).len() == 1
    });
    assert_eq!(
        messages(&b_events, true),
        vec![b"hello".to_vec(), Vec::new()]
    );
    assert_eq!(messages(&b_events, false), vec![b"pos".to_vec()]);
    // Everything acked, nothing left in flight.
    drain_acks(&mut a, &mut b);
    assert_eq!(a.in_flight(), 0);
    assert_eq!(a.stats().retransmissions, 0);
}

#[test]
fn fragmentation_large_messages() {
    let (mut a, mut b) = pair(Config::default());
    let big: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
    let medium: Vec<u8> = (0..5_000u32).map(|i| (i % 97) as u8).collect();
    a.send_reliable(&big).unwrap();
    a.send_unreliable(&medium).unwrap();
    let (_, b_events) = drive(&mut a, &mut b, 1, 1000, |_, be| {
        messages(be, true).len() == 1 && messages(be, false).len() == 1
    });
    assert_eq!(messages(&b_events, true), vec![big]);
    assert_eq!(messages(&b_events, false), vec![medium]);
}

#[test]
fn reliable_survives_loss_dup_and_reorder_in_order() {
    let loss = LossConfig {
        loss: 0.20,
        duplicate: 0.10,
        reorder: 4,
        seed: 12345,
    };
    let (mut a, mut b) = lossy_pair(loss, Config::default());
    let sent: Vec<Vec<u8>> = (0..200)
        .map(|i| format!("msg-{i:04}-{}", "x".repeat(i % 50)).into_bytes())
        .collect();
    for m in &sent {
        a.send_reliable(m).unwrap();
    }
    let (_, b_events) = drive(&mut a, &mut b, 10, 20_000, |_, be| {
        messages(be, true).len() == sent.len()
    });
    // Exactly once, in send order, byte-identical.
    assert_eq!(messages(&b_events, true), sent);
    assert!(a.stats().retransmissions > 0, "loss must force retransmits");
    drain_acks(&mut a, &mut b);
    assert_eq!(a.in_flight(), 0);
}

#[test]
fn reliable_survives_heavy_loss() {
    let loss = LossConfig {
        loss: 0.50,
        duplicate: 0.0,
        reorder: 0,
        seed: 777,
    };
    let (mut a, mut b) = lossy_pair(loss, Config::default());
    for i in 0..50 {
        a.send_reliable(format!("m{i}").as_bytes()).unwrap();
    }
    let (_, b_events) = drive(&mut a, &mut b, 10, 50_000, |_, be| {
        messages(be, true).len() == 50
    });
    let got = messages(&b_events, true);
    assert_eq!(got.len(), 50);
    for (i, m) in got.iter().enumerate() {
        assert_eq!(m, &format!("m{i}").into_bytes());
    }
}

#[test]
fn unreliable_under_loss_is_subset_without_duplicates() {
    let loss = LossConfig {
        loss: 0.5,
        duplicate: 0.5,
        reorder: 3,
        seed: 99,
    };
    let (mut a, mut b) = lossy_pair(loss, Config::default());
    for i in 0..200 {
        a.send_unreliable(format!("u{i}").as_bytes()).unwrap();
    }
    // Unreliable: no retransmission, so a bounded number of polls drains it.
    let (_, b_events) = drive(&mut a, &mut b, 1, 200, |_, _| false);
    let got = messages(&b_events, false);
    assert!(!got.is_empty(), "some messages should get through");
    assert!(got.len() < 200, "50% loss must drop some, got {}", got.len());
    let mut seen = std::collections::HashSet::new();
    for m in &got {
        assert!(seen.insert(m.clone()), "duplicate delivered: {m:?}");
        let text = String::from_utf8(m.clone()).unwrap();
        let n: u32 = text[1..].parse().unwrap();
        assert!(n < 200);
    }
    assert_eq!(a.stats().retransmissions, 0);
}

#[test]
fn duplicate_everything_still_exactly_once() {
    let loss = LossConfig {
        loss: 0.0,
        duplicate: 1.0,
        reorder: 0,
        seed: 5,
    };
    let (mut a, mut b) = lossy_pair(loss, Config::default());
    for i in 0..20 {
        a.send_reliable(format!("r{i}").as_bytes()).unwrap();
        a.send_unreliable(format!("u{i}").as_bytes()).unwrap();
    }
    let (_, b_events) = drive(&mut a, &mut b, 1, 1000, |_, be| {
        messages(be, true).len() == 20 && messages(be, false).len() == 20
    });
    assert_eq!(messages(&b_events, true).len(), 20);
    assert_eq!(messages(&b_events, false).len(), 20);
    assert!(b.stats().duplicate_packets > 0);
}

#[test]
fn timeout_retransmit_and_dedup() {
    let (mut a, mut b) = pair(Config::default());
    a.send_reliable(b"important").unwrap();
    a.poll(0);
    assert_eq!(a.in_flight(), 1);
    // Peer never polls; RTO fires and the packet is retransmitted.
    a.poll(10_000);
    assert!(a.stats().retransmissions >= 1);
    // Now the peer polls and sees both copies: delivered exactly once.
    let events = b.poll(10_000);
    assert_eq!(messages(&events, true), vec![b"important".to_vec()]);
    // Ack flows back; sender drains.
    a.poll(10_001);
    assert_eq!(a.in_flight(), 0);
}

#[test]
fn sequence_wrap() {
    let cfg = Config {
        initial_seq: u32::MAX - 2,
        ..Config::default()
    };
    let (mut a, mut b) = pair(cfg);
    // A fragmented message (several packets) straddling the wrap, plus more.
    a.send_reliable(&vec![7u8; 5_000]).unwrap();
    for i in 0..10 {
        a.send_reliable(format!("w{i}").as_bytes()).unwrap();
    }
    let (_, b_events) = drive(&mut a, &mut b, 1, 1000, |_, be| {
        messages(be, true).len() == 11
    });
    let got = messages(&b_events, true);
    assert_eq!(got.len(), 11);
    assert_eq!(got[0], vec![7u8; 5_000]);
    assert_eq!(got[10], b"w9".to_vec());
    drain_acks(&mut a, &mut b);
    assert_eq!(a.in_flight(), 0);
}

#[test]
fn congestion_window_bounds_in_flight() {
    let cfg = Config {
        initial_cwnd: 4.0,
        ..Config::default()
    };
    let (mut a, mut b) = pair(cfg);
    for i in 0..100 {
        a.send_reliable(format!("c{i}").as_bytes()).unwrap();
    }
    a.poll(0);
    assert!(a.in_flight() <= 4, "in_flight={}", a.in_flight());
    assert!(a.queued() >= 96);
    // As acks return the window grows and everything eventually delivers.
    let (_, b_events) = drive(&mut a, &mut b, 1, 1000, |_, be| {
        messages(be, true).len() == 100
    });
    assert_eq!(messages(&b_events, true).len(), 100);
    assert!(a.congestion_window() > 4, "window should have grown");
}

#[test]
fn ping_pong_measures_rtt() {
    let (mut a, mut b) = pair(Config::default());
    a.send_ping();
    a.poll(100);
    b.poll(150); // 50 ms one way
    let events = a.poll(200);
    assert!(events.iter().any(|e| matches!(
        e,
        Event::Pong { rtt_ms: 100, .. }
    )));
}

#[test]
fn max_retries_reports_send_failed() {
    let cfg = Config {
        max_retries: Some(2),
        ..Config::default()
    };
    let (mut a, _b) = pair(cfg); // peer never polls, never acks
    let msg_id = a.send_reliable(b"doomed").unwrap();
    let mut failed = false;
    let mut now = 0;
    for _ in 0..20 {
        for e in a.poll(now) {
            if e == (Event::SendFailed { msg_id }) {
                failed = true;
            }
        }
        now += 5_000;
    }
    assert!(failed);
    assert_eq!(a.in_flight(), 0);
}

#[test]
fn oversize_message_and_bad_config_rejected() {
    let cfg = Config {
        max_message_bytes: 1024,
        ..Config::default()
    };
    let (mut a, _b) = pair(cfg);
    assert!(a.send_reliable(&vec![0u8; 1025]).is_err());
    assert!(a.send_unreliable(&vec![0u8; 1025]).is_err());
    assert!(a.send_reliable(&vec![0u8; 1024]).is_ok());

    let (t, _t2) = LoopbackTransport::pair();
    let bad = Config {
        mtu: 10,
        ..Config::default()
    };
    assert!(Connection::new(Box::new(t), bad).is_err());
}

#[test]
fn malformed_packets_are_dropped_not_fatal() {
    let (mut raw, b) = LoopbackTransport::pair();
    let mut b = Connection::new(Box::new(b), Config::default()).unwrap();
    // Garbage of several shapes, including a plausible-looking data header.
    raw.send(&[99, 1, 2, 3]).unwrap();
    raw.send(&[]).unwrap();
    raw.send(&[1, 1, 0, 0]).unwrap();
    raw.send(&[2, 0, 0]).unwrap();
    let events = b.poll(0);
    assert!(events.is_empty());
    assert_eq!(b.stats().malformed_packets, 4);
}

#[test]
fn real_udp_loopback() {
    // Bind both ends on ephemeral ports, then rebind knowing each other's
    // address: use two sockets created in sequence via a fixed free-ish
    // approach — bind b first to learn its port, then a pointing at b,
    // then recreate b pointing at a (same local addr).
    let probe = UdpTransport::bind("127.0.0.1:0".parse().unwrap(), "127.0.0.1:9".parse().unwrap())
        .unwrap();
    let b_addr = probe.local_addr().unwrap();
    drop(probe);
    let a_udp = UdpTransport::bind("127.0.0.1:0".parse().unwrap(), b_addr).unwrap();
    let a_addr = a_udp.local_addr().unwrap();
    let b_udp = UdpTransport::bind(b_addr, a_addr).unwrap();
    let mut a = Connection::new(Box::new(a_udp), Config::default()).unwrap();
    let mut b = Connection::new(Box::new(b_udp), Config::default()).unwrap();

    let big = vec![42u8; 20_000];
    a.send_reliable(b"over real udp").unwrap();
    a.send_reliable(&big).unwrap();
    a.send_unreliable(b"fast").unwrap();

    let start = std::time::Instant::now();
    let mut b_events = Vec::new();
    while start.elapsed() < std::time::Duration::from_secs(5) {
        let now = start.elapsed().as_millis() as u64;
        a.poll(now);
        b_events.extend(b.poll(now));
        if messages(&b_events, true).len() == 2 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(
        messages(&b_events, true),
        vec![b"over real udp".to_vec(), big]
    );
}

#[test]
fn reliable_5000_messages_at_30_percent_loss() {
    // Regression test: an earlier version collapsed its congestion window
    // on every timeout batch and crawled at this loss rate.
    let loss = LossConfig {
        loss: 0.30,
        duplicate: 0.0,
        reorder: 0,
        seed: 4242,
    };
    let (mut a, mut b) = lossy_pair(loss, Config::default());
    for i in 0..5000 {
        a.send_reliable(format!("m{i:05}").as_bytes()).unwrap();
    }
    // Manual loop: drive()'s closure would rescan all events every step.
    let mut delivered = 0usize;
    let mut last: Vec<u8> = Vec::new();
    let mut now = 0u64;
    for _ in 0..200_000 {
        a.poll(now);
        for e in b.poll(now) {
            if let Event::Message { reliable: true, data } = e {
                delivered += 1;
                last = data;
            }
        }
        if delivered == 5000 {
            break;
        }
        now += 1;
    }
    assert_eq!(delivered, 5000);
    assert_eq!(last, b"m04999".to_vec());
}
