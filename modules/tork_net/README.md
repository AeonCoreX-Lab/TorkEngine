# tork_net — reliable/unreliable UDP channel for TorkEngine (Rust)

One `Connection` to one peer, two message channels over UDP:

- **Reliable**: fragmented, sequenced, selectively acked, retransmitted
  (timeout + fast retransmit), congestion-window bound, delivered
  **exactly once, in send order**.
- **Unreliable**: fragmented, sent once, delivered at most once in any
  order or not at all. For state that is superseded next frame.

```rust
use tork_net::{Config, Connection, Event, UdpTransport};

let udp = UdpTransport::bind("0.0.0.0:0".parse().unwrap(),
                             "203.0.113.7:7777".parse().unwrap())?;
let mut conn = Connection::new(Box::new(udp), Config::default())?;
conn.send_reliable(b"join zoo")?;
conn.send_unreliable(b"pos 1.0 2.0")?;
// Once per frame, with a monotonic millisecond clock:
for event in conn.poll(now_ms) {
    if let Event::Message { reliable, data } = event { /* ... */ }
}
```

Time is caller-driven (`poll(now_ms)`), so the engine controls scheduling
and tests simulate latency/loss deterministically.

## Licence / provenance

The design is in the spirit of Valve's GameNetworkingSockets
(message-oriented reliable + unreliable lanes over UDP, selective acks).
GameNetworkingSockets is BSD-3-Clause, **but no GNS code is used, copied
or ported here** — this is TorkEngine's own clean-room Rust implementation
of the same well-known ideas (sequence numbers, selective-ack bitfields,
Jacobson/Karels RTO, AIMD congestion window), written from first
principles. This crate is MIT (AeonCoreX) and has **zero external
dependencies** (std only).

## What's here

- **Wire format** (`packet.rs`): 14-byte data header (kind, flags, seq,
  msg_id, frag_index, frag_count) + payload; 9-byte selective ack
  (`ack_seq` + 32-bit bitfield of the preceding sequences); ping/pong.
  MTU default 1200 bytes to avoid IP fragmentation.
- **Sequence numbers** (`seq.rs`): wrapping u32 serial arithmetic; tested
  across the wrap point. Reliable and unreliable channels have independent
  sequence/message-id spaces.
- **Fragmentation/reassembly** (`reassembly.rs`): messages up to
  `max_message_bytes` (default 1 MiB) split across packets; bounded
  partial count, oversize/inconsistent fragments rejected, unreliable
  partials expire, reliable partials never expire (their fragments were
  acked and will not be resent).
- **Reliability** (`connection.rs`): selective acks (immediate on gap or
  duplicate, at least every 16 packets so the 32-bit ack window never
  slides past unacked data; very old retransmissions get their own ack),
  duplicate suppression, ordered exactly-once delivery, receiver-side
  backpressure (`recv_window_messages`: far-ahead messages are not acked),
  optional `max_retries` with `Event::SendFailed` (default: retry forever,
  since giving up breaks the peer's ordered stream).
- **Congestion + RTT** (`congestion.rs`): basic TCP-style AIMD window
  (slow start, congestion avoidance, halve on fast retransmit, collapse
  to 1 on timeout; one response per RTO interval) and Jacobson/Karels
  RTO estimation with Karn's algorithm and exponential backoff.
  Fast retransmit triggers from duplicate acks and from selective-ack
  holes (≥3 later packets received while one is missing).
- **Transports** (`transport.rs`): `LoopbackTransport` in-memory pair and
  `UdpTransport` (real non-blocking, `connect()`ed UDP socket).
- **Loss simulation** (`sim.rs`): `LossyTransport` wraps any transport
  with seeded, deterministic drop/duplicate/reorder for tests.

## Bench (loopback, 2026-12-26)

`cargo run --release --example bench`. Loopback has zero latency, so
these measure this crate's processing cost, not a real network; simulated
time advances 1 ms per poll round. Numbers vary run to run on this shared
machine; representative run:

```text
reliable 256B x20000, no loss          delivered=20000/20000 0.016s 1240568 msg/s 302.9 MiB/s retransmits=0 cwnd=1024
unreliable 256B x20000, no loss        delivered=20000/20000 0.049s  407924 msg/s  99.6 MiB/s retransmits=0 cwnd=4
reliable 256B x20000, 10% loss         delivered=20000/20000 0.031s  645275 msg/s 157.5 MiB/s retransmits=5054 cwnd=23
reliable 256B x5000, 30% loss          delivered=5000/5000   0.027s  187654 msg/s  46.4 MiB/s retransmits=2942 cwnd=1
reliable 64KiB x100 fragmented         delivered=100/100     0.036s    2803 msg/s 175.2 MiB/s retransmits=0 cwnd=1024
reliable 1MiB x10 fragmented           delivered=10/10       0.017s     603 msg/s 602.6 MiB/s retransmits=0 cwnd=1024
```

Loss is applied in both directions (acks are lost too). At 30% loss the
congestion window correctly collapses; delivery still completes.

## Tests

34 tests (`cargo test --release`): 18 unit (wire format, ack coverage,
seq wrap, congestion/RTT math, reassembly limits, loss sim) + 15
integration + 1 doc test. Integration covers: reliable/unreliable
roundtrip incl. empty messages, 100 KB fragmentation, exactly-once
in-order delivery under 20% loss + 10% duplication + reordering, 50%
loss, 5000 messages at 30% loss (regression: window-collapse crawl),
unreliable subset-without-duplicates under loss, duplicate-everything,
timeout retransmit + dedup, sequence wrap with fragmentation, congestion
window bounding in-flight packets, ping/pong RTT, `max_retries`
`SendFailed`, oversize/bad-config rejection, malformed packets dropped
not fatal, and a real UDP socket roundtrip on 127.0.0.1.

## Limits (honest)

- **One peer per `Connection`**; no server/multi-peer manager, no NAT
  traversal, no connection handshake or disconnect protocol yet — both
  ends must simply start polling (message ids start at 0 on both sides).
- **No encryption or authentication.** Anyone who can send UDP packets to
  the socket can inject messages (the connected socket filters by peer
  address only). Do not expose to untrusted networks as-is.
- Congestion control is basic AIMD: no pacing, no bandwidth estimation,
  no ECN, not tuned against real internet paths. Unreliable traffic is
  not window-bound and can crowd out reliable traffic if abused.
- No bandwidth/rate limiting, no prioritised lanes beyond the two
  channels, no partial-reliability (ordered-but-droppable) mode.
- Receiver memory is bounded by config, but a peer that never sends the
  missing message holds the ordered stream (by design); `max_retries`
  on the sender breaks that stream permanently.
