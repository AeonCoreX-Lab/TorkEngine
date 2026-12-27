# tork_net — reliable/unreliable UDP channel for TorkEngine (Rust)

Reliable UDP + **authenticated encryption** (Noise IK handshake,
ChaCha20-Poly1305 session, replay protection) + **relay forwarding**
(room/peer routing, bandwidth caps, end-to-end encrypted through the
relay).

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

### Secure connection (default `secure` feature)

Wrap any transport in `SecureTransport`; `Connection` runs unchanged
on top. The initiator must know the responder's static public key
(pinned in the build / server browser — the "K" in Noise IK):

```rust
use std::sync::Arc;
use tork_net::{Config, Connection, Identity, SecureConfig, SecureTransport,
               UdpTransport, SECURE_OVERHEAD};

// Client: dial a server whose public key is pinned.
let my_identity = Identity::generate(); // persist with to_bytes()
let udp = UdpTransport::bind(local, server_addr)?;
let secure = SecureTransport::initiator(
    Box::new(udp), &my_identity, server_public_key,
    SecureConfig::default(), now_ms)?;
let cfg = Config { mtu: 1200 - SECURE_OVERHEAD, ..Config::default() };
let mut conn = Connection::new(Box::new(secure), cfg)?;
conn.send_reliable(b"join zoo")?; // queued until handshake completes

// Server: one SecureTransport per peer, optional allowlist authorizer.
let secure = SecureTransport::responder(
    Box::new(udp), Arc::new(server_identity), SecureConfig::default(),
    Some(Box::new(|peer_key| allowlist.contains(peer_key))));
```

### Relay (peers behind NAT)

`RelayCore` is the transport-agnostic forwarding core (rooms, peer
bindings, bandwidth caps); the host owns the UDP socket and control
plane. Peers stack `Connection → SecureTransport → RelayTransport →
UdpTransport(relay)`, so the relay forwards ciphertext it cannot read:

```rust
use tork_net::{RelayConfig, RelayCore, RelayTransport};
// Host side, after authenticating the peer on the control plane:
let mut relay = RelayCore::new(RelayConfig::default());
relay.join(room_id, peer_id, peer_endpoint, now_ms)?;
// Per inbound datagram: forward each action on the socket.
for action in relay.handle_datagram(from, &datagram, now_ms) {
    socket.send_to(&action.datagram, action.to)?;
}
relay.tick(now_ms); // evict silent peers
```

## Licence / provenance

The design is in the spirit of Valve's GameNetworkingSockets
(message-oriented reliable + unreliable lanes over UDP, selective acks).
GameNetworkingSockets is BSD-3-Clause, **but no GNS code is used, copied
or ported here** — this is TorkEngine's own clean-room Rust implementation
of the same well-known ideas (sequence numbers, selective-ack bitfields,
Jacobson/Karels RTO, AIMD congestion window), written from first
principles. This crate is MIT (AeonCoreX). The reliable-UDP core and
the relay are std-only; the default `secure` feature adds
authenticated encryption built **exclusively on proven crates — no
cryptography is hand-rolled** (licences verified from the crates'
own manifests, 2026-12-27):

| Crate | Role | Licence |
|---|---|---|
| `chacha20poly1305` 0.10 | RFC 8439 AEAD | Apache-2.0 OR MIT |
| `x25519-dalek` 2 | RFC 7748 X25519 | BSD-3-Clause |
| `hkdf` 0.12, `sha2` 0.10 | RFC 5869 HKDF, SHA-256 | MIT OR Apache-2.0 |
| `rand_core` 0.6 (`getrandom`) | OS CSPRNG | MIT OR Apache-2.0 |

`cargo build --no-default-features` keeps the zero-dependency core.

### Primary sources (design citations)

- Trevor Perrin, *The Noise Protocol Framework*, revision 34
  (2018-07-11), <https://noiseprotocol.org/noise.html> — IK pattern
  (§7.4: `<- s` / `-> e, es, s, ss` / `<- e, ee, se`), SymmetricState
  MixHash/MixKey/EncryptAndHash/Split (§5.2), HKDF chaining (§4.3),
  counter-nonce encoding (§5.1). Protocol name:
  `Noise_IK_25519_ChaChaPoly_SHA256`; no in-band negotiation, so no
  downgrade surface.
- Jason A. Donenfeld, *WireGuard: Next Generation Kernel Network
  Tunnel*, NDSS 2017 (2020 revision),
  <https://www.wireguard.com/papers/wireguard.pdf> — IK in production,
  initiator identity hiding, silence toward unauthenticated packets
  (§5.1), encrypted-timestamp handshake anti-replay (§5.3),
  counter-nonce + sliding-window replay filter checked **after** tag
  verification (§5.4), rekey/message limits (§6).
- RFC 8439, *ChaCha20 and Poly1305 for IETF Protocols* (2018), §2.8
  AEAD construction (256-bit key, 96-bit nonce, 128-bit tag).
- RFC 7748, *Elliptic Curves for Security* (2016), §6.1 X25519 and
  the all-zero (small-order / non-contributory) shared-secret check,
  which this crate enforces on every DH.
- RFC 5869, *HKDF* (2010), as instantiated by Noise §4.3.

Ideas are implemented in TorkEngine's own modular Rust; no WireGuard,
Noise-reference, or GameNetworkingSockets code is copied.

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
- **Identity** (`identity.rs`, `secure`): long-term X25519 static
  keypair per peer; public half is the authenticated identity to pin
  and allowlist, secret half persists via `to_bytes()`/`from_bytes()`.
- **Handshake** (`noise.rs`, `secure`): full Noise IK state machine —
  prologue binding (game/build/room context), encrypted handshake
  payloads (join token / welcome), initiator identity hiding,
  small-order DH rejection, handshake-hash channel binding, and a
  timestamp replay guard for message 1.
- **Session** (`session.rs`, `secure`): directional ChaCha20-Poly1305
  keys, 64-bit counter nonces (never reused; hard cap 2^32 messages
  per key), header bound as AEAD associated data, `needs_rekey`
  policy (age/messages), keys zeroized on drop. Overhead 24 B.
- **Replay protection** (`replay.rs`, `secure`): 2048-packet sliding
  window over session counters, consulted only after AEAD
  verification so forged packets cannot burn window slots.
- **Secure transport** (`secure_transport.rs`, `secure`): handshake +
  session around any `Transport`. Message-1 retransmission (timer
  via `tick()` and automatically from send/recv, so `Connection`-only
  polling still recovers), cached message-2 answer to retransmitted
  message 1, silence toward unauthenticated/forged/unauthorized
  packets, bounded plaintext queue flushed on establishment,
  allowlist authorizer hook. Overhead `SECURE_OVERHEAD` = 25 B.
- **Relay** (`relay.rs` + `ratelimit.rs`): `RelayCore` rooms/peers
  with endpoint binding (anti-spoof), unicast + room broadcast,
  token-bucket bandwidth caps per peer (ingress), per room and
  global (egress, charged per forwarded copy — no amplification),
  oversize/malformed/unknown drops, silent-peer eviction, stats.
  `RelayTransport` is the client side; payloads stay end-to-end
  encrypted, the relay sees only the 16-byte routing header.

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

### Secure + relay bench (2026-12-27)

`cargo run --release --example bench_secure`. Same caveats: in-memory,
shared machine, representative run:

```text
noise IK handshake (both sides) x2000    1.740s      1149 hs/s   870.1 us/hs
seal 256B x50000  0.168s   298026 pkt/s    72.8 MiB/s | open 0.162s   308859 pkt/s    75.4 MiB/s
seal 1175B x50000 0.324s   154176 pkt/s   172.8 MiB/s | open 0.291s   172097 pkt/s   192.8 MiB/s
secure reliable 256B x20000  delivered=20000/20000 0.163s   122390 msg/s    29.9 MiB/s
relay forward 272B x200000  forwarded=200000 0.032s  6231900 pkt/s 1616.6 MiB/s
```

Handshake cost is 6 X25519 DH operations across both sides; at
~0.9 ms per connection it is irrelevant next to a network round trip.
AEAD cost is ~3 µs per game-sized packet.

## Tests

76 tests (`cargo test --release`): 50 unit + 25 integration + 1 doc
test; `--no-default-features` runs the 46-test plaintext core. Unit
coverage adds: Noise IK agreement, wrong pinned key / prologue
mismatch / tampered message / small-order ephemeral rejection,
identity hiding on the wire, handshake replay guard, session
seal/open, tamper/wrong-header/wrong-key rejection without burning
replay slots, replay vs out-of-order, rekey policy, replay-window
edges, token-bucket refill/caps, relay unicast/broadcast routing,
spoof/unknown/malformed/oversize drops, room isolation, per-peer and
per-copy room bandwidth caps, peer eviction and limits. Integration
(`tests/secure.rs`) covers: secure reliable roundtrip, pre-handshake
queueing, exactly-once delivery under 20% loss + duplication +
reorder through the encrypted session, handshake retransmission
after msg1/msg2 loss (via `tick()` and via `Connection`-poll only),
replayed handshake + forged packet silence, unauthorized-peer
rejection, handshake payloads, end-to-end encryption through
`RelayCore` (relay sees only ciphertext), and a real-UDP secure
roundtrip. Plaintext integration covers: reliable/unreliable
roundtrip incl. empty messages, 100 KB fragmentation, exactly-once
in-order delivery under 20% loss + 10% duplication + reordering, 50%
loss, 5000 messages at 30% loss (regression: window-collapse crawl),
unreliable subset-without-duplicates under loss, duplicate-everything,
timeout retransmit + dedup, sequence wrap with fragmentation, congestion
window bounding in-flight packets, ping/pong RTT, `max_retries`
`SendFailed`, oversize/bad-config rejection, malformed packets dropped
not fatal, and a real UDP socket roundtrip on 127.0.0.1.

## Limits (honest)

- **One peer per `Connection`/`SecureTransport`**; a server creates one
  per peer and routes datagrams to them (the relay core does this for
  relayed peers; a direct-UDP multi-peer server socket manager is not
  built yet). No NAT traversal (hole punching) — the relay is the
  answer for unreachable peers. No disconnect protocol yet.
- **Plaintext mode is unauthenticated.** Without the `secure` feature
  (or without wrapping in `SecureTransport`), anyone who can send UDP
  packets to the socket can inject messages. Do not expose plaintext
  transports to untrusted networks.
- **Handshake replay guard is per-responder-endpoint state** (like
  WireGuard's per-peer timestamp): a captured message 1 replayed at a
  *fresh* responder instance that never saw this initiator is
  indistinguishable from a new connection attempt — but it still
  cannot read or forge session traffic (the attacker lacks the
  initiator's static/ephemeral secrets), and the genuine initiator's
  next handshake with a newer timestamp supersedes it. Initiators
  must use a strictly increasing timestamp across restarts (e.g.
  wall-clock ms) or be replay-rejected until their clock passes the
  last session.
- **No cookie/DoS puzzle** (WireGuard mac1/mac2): message 1 costs the
  responder DH work before authorization. Rate-limit handshake
  attempts at the socket/host layer if exposed to hostile traffic;
  the relay's per-peer caps help for relayed peers.
- **Rekey = new handshake.** `needs_rekey` signals; seamless in-place
  rekeying (WireGuard-style session rotation under one connection)
  is not implemented — re-dial and swap transports.
- **Relay control plane is the host's job**: `RelayCore::join` trusts
  the caller to have authenticated the peer and authorized the room.
  A malicious relay can drop/misroute but not read or forge payloads.
- Congestion control is basic AIMD: no pacing, no bandwidth estimation,
  no ECN, not tuned against real internet paths. Unreliable traffic is
  not window-bound and can crowd out reliable traffic if abused.
- No prioritised lanes beyond the two channels, no
  partial-reliability (ordered-but-droppable) mode. Bandwidth caps
  exist at the relay; direct connections rely on the congestion
  window only.
- Receiver memory is bounded by config, but a peer that never sends the
  missing message holds the ordered stream (by design); `max_retries`
  on the sender breaks that stream permanently.
