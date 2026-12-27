//! Relay forwarding: room/peer routing for peers that cannot reach
//! each other directly (NAT), in the spirit of Steam Datagram Relay
//! / Photon-style game relays — but with a stricter privacy rule:
//! **the relay forwards opaque bytes and cannot read game traffic.**
//! Peers run their Noise IK session end-to-end *through* the relay
//! ([`SecureTransport`](crate::secure_transport::SecureTransport)
//! over [`RelayTransport`]); the relay only sees the small routing
//! header below plus ciphertext.
//!
//! ```text
//! peer A ──UDP──▶ relay ──UDP──▶ peer B
//!   Connection → SecureTransport(A↔B keys) → RelayTransport → UDP
//! ```
//!
//! This module is the transport-agnostic core: [`RelayCore`] owns
//! rooms, peer bindings, and bandwidth limits, and turns each
//! inbound datagram into a list of [`RelayAction`]s (forward this
//! datagram to that endpoint). The host process owns the actual UDP
//! socket and the control plane (who may register/join — typically
//! authenticated over each peer's own Noise session with the relay,
//! or an account token); the core enforces that data-plane
//! datagrams only flow between registered room members, that a peer
//! cannot spoof another peer's id from a different endpoint, and
//! that per-peer / per-room / global bandwidth caps hold. Excess
//! traffic is dropped, never queued.
//!
//! Data-plane wire format (16-byte header + opaque payload):
//! `magic "TKR1" ‖ room: u32 LE ‖ src_peer: u32 LE ‖ dst_peer: u32 LE`
//! where `dst_peer == 0` broadcasts to the room (except the sender).
//! The header is outside the end-to-end AEAD; a malicious relay could
//! misroute or drop, but cannot forge or read payloads — receivers
//! authenticate by session key and replay window regardless of
//! which path a datagram took.

use crate::error::{NetError, Result};
use crate::ratelimit::TokenBucket;
use crate::transport::Transport;
use std::collections::HashMap;
use std::net::SocketAddr;

pub const RELAY_MAGIC: [u8; 4] = *b"TKR1";
pub const RELAY_HEADER_LEN: usize = 16;
/// `dst_peer` value meaning "everyone else in the room".
pub const BROADCAST: u32 = 0;

#[derive(Debug, Clone)]
pub struct RelayConfig {
    pub max_rooms: usize,
    pub max_peers_per_room: usize,
    pub max_datagram_bytes: usize,
    /// Ingress cap per peer (0 = unlimited).
    pub peer_bytes_per_sec: u64,
    pub peer_burst_bytes: u64,
    /// Egress cap per room, charged per forwarded copy (0 = unlimited).
    pub room_bytes_per_sec: u64,
    pub room_burst_bytes: u64,
    /// Global egress cap (0 = unlimited).
    pub global_bytes_per_sec: u64,
    pub global_burst_bytes: u64,
    /// Peers silent longer than this are evicted by `tick`.
    pub peer_timeout_ms: u64,
}

impl Default for RelayConfig {
    fn default() -> Self {
        RelayConfig {
            max_rooms: 1024,
            max_peers_per_room: 64,
            max_datagram_bytes: 1400,
            // Generous for game state, fatal for amplification abuse:
            // 256 KiB/s per peer, 4 MiB/s per room, 64 MiB/s global.
            peer_bytes_per_sec: 256 * 1024,
            peer_burst_bytes: 256 * 1024,
            room_bytes_per_sec: 4 * 1024 * 1024,
            room_burst_bytes: 4 * 1024 * 1024,
            global_bytes_per_sec: 64 * 1024 * 1024,
            global_burst_bytes: 64 * 1024 * 1024,
            peer_timeout_ms: 30_000,
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct RelayStats {
    pub forwarded_datagrams: u64,
    pub forwarded_bytes: u64,
    pub dropped_malformed: u64,
    pub dropped_unknown_room_or_peer: u64,
    pub dropped_spoofed_source: u64,
    pub dropped_rate_limited: u64,
    pub dropped_oversize: u64,
    pub peers_evicted: u64,
}

/// One forwarding decision for the host socket to execute.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelayAction {
    pub to: SocketAddr,
    pub datagram: Vec<u8>,
}

struct Peer {
    endpoint: SocketAddr,
    bucket: TokenBucket,
    last_seen_ms: u64,
}

struct Room {
    peers: HashMap<u32, Peer>,
    bucket: TokenBucket,
}

/// The relay core. All time is caller-driven monotonic milliseconds.
pub struct RelayCore {
    cfg: RelayConfig,
    rooms: HashMap<u32, Room>,
    global_bucket: TokenBucket,
    stats: RelayStats,
}

impl RelayCore {
    pub fn new(cfg: RelayConfig) -> RelayCore {
        let global_bucket =
            TokenBucket::new(cfg.global_bytes_per_sec, cfg.global_burst_bytes);
        RelayCore {
            cfg,
            rooms: HashMap::new(),
            global_bucket,
            stats: RelayStats::default(),
        }
    }

    pub fn stats(&self) -> RelayStats {
        self.stats
    }

    pub fn room_count(&self) -> usize {
        self.rooms.len()
    }

    pub fn peer_count(&self, room: u32) -> usize {
        self.rooms.get(&room).map_or(0, |r| r.peers.len())
    }

    /// Register `peer` in `room` bound to `endpoint`. Control-plane
    /// call: the host must already have authenticated this peer
    /// (account / relay session) and authorized the room join.
    /// Re-registering the same peer moves its endpoint binding
    /// (NAT rebinding / reconnect) and resets its timeout.
    pub fn join(
        &mut self,
        room: u32,
        peer: u32,
        endpoint: SocketAddr,
        now_ms: u64,
    ) -> Result<()> {
        if peer == BROADCAST {
            return Err(NetError::InvalidConfig("peer id 0 is broadcast"));
        }
        if !self.rooms.contains_key(&room) {
            if self.rooms.len() >= self.cfg.max_rooms {
                return Err(NetError::InvalidConfig("relay room limit reached"));
            }
            self.rooms.insert(
                room,
                Room {
                    peers: HashMap::new(),
                    bucket: TokenBucket::new(
                        self.cfg.room_bytes_per_sec,
                        self.cfg.room_burst_bytes,
                    ),
                },
            );
        }
        let room_state = self.rooms.get_mut(&room).unwrap();
        if !room_state.peers.contains_key(&peer)
            && room_state.peers.len() >= self.cfg.max_peers_per_room
        {
            return Err(NetError::InvalidConfig("room peer limit reached"));
        }
        room_state.peers.insert(
            peer,
            Peer {
                endpoint,
                bucket: TokenBucket::new(
                    self.cfg.peer_bytes_per_sec,
                    self.cfg.peer_burst_bytes,
                ),
                last_seen_ms: now_ms,
            },
        );
        Ok(())
    }

    pub fn leave(&mut self, room: u32, peer: u32) {
        if let Some(room_state) = self.rooms.get_mut(&room) {
            room_state.peers.remove(&peer);
            if room_state.peers.is_empty() {
                self.rooms.remove(&room);
            }
        }
    }

    /// Evict peers silent past `peer_timeout_ms`; returns evictions.
    pub fn tick(&mut self, now_ms: u64) -> usize {
        let timeout = self.cfg.peer_timeout_ms;
        let mut evicted = 0;
        self.rooms.retain(|_, room| {
            room.peers.retain(|_, peer| {
                let alive = now_ms.saturating_sub(peer.last_seen_ms) <= timeout;
                if !alive {
                    evicted += 1;
                }
                alive
            });
            !room.peers.is_empty()
        });
        self.stats.peers_evicted += evicted as u64;
        evicted
    }

    /// Process one inbound data-plane datagram from `from`.
    /// Returns the datagrams to forward (possibly none). Every drop
    /// path is silent on the wire and counted in stats — a relay
    /// must never be usable as an amplifier or reflector: output
    /// bytes are charged against room+global caps per copy, and
    /// broadcast fan-out is bounded by `max_peers_per_room`.
    pub fn handle_datagram(
        &mut self,
        from: SocketAddr,
        datagram: &[u8],
        now_ms: u64,
    ) -> Vec<RelayAction> {
        let mut actions = Vec::new();
        if datagram.len() > self.cfg.max_datagram_bytes {
            self.stats.dropped_oversize += 1;
            return actions;
        }
        let Some(header) = parse_header(datagram) else {
            self.stats.dropped_malformed += 1;
            return actions;
        };
        let (room_id, src, dst) = header;
        let Some(room) = self.rooms.get_mut(&room_id) else {
            self.stats.dropped_unknown_room_or_peer += 1;
            return actions;
        };
        // Source must be a registered member speaking from its bound
        // endpoint — otherwise anyone could inject as any peer.
        match room.peers.get_mut(&src) {
            Some(peer) if peer.endpoint == from => {
                peer.last_seen_ms = now_ms;
                if !peer.bucket.try_consume(datagram.len(), now_ms) {
                    self.stats.dropped_rate_limited += 1;
                    return actions;
                }
            }
            Some(_) => {
                self.stats.dropped_spoofed_source += 1;
                return actions;
            }
            None => {
                self.stats.dropped_unknown_room_or_peer += 1;
                return actions;
            }
        }
        let targets: Vec<SocketAddr> = if dst == BROADCAST {
            room.peers
                .iter()
                .filter(|(&id, _)| id != src)
                .map(|(_, p)| p.endpoint)
                .collect()
        } else if dst == src {
            Vec::new() // no self-delivery
        } else {
            match room.peers.get(&dst) {
                Some(peer) => vec![peer.endpoint],
                None => {
                    self.stats.dropped_unknown_room_or_peer += 1;
                    return actions;
                }
            }
        };
        for to in targets {
            // Charge each forwarded copy against room + global caps.
            let room = self.rooms.get_mut(&room_id).unwrap();
            if !room.bucket.try_consume(datagram.len(), now_ms)
                || !self.global_bucket.try_consume(datagram.len(), now_ms)
            {
                self.stats.dropped_rate_limited += 1;
                continue;
            }
            self.stats.forwarded_datagrams += 1;
            self.stats.forwarded_bytes += datagram.len() as u64;
            actions.push(RelayAction {
                to,
                datagram: datagram.to_vec(),
            });
        }
        actions
    }
}

/// Encode a relay data-plane header. Payload follows verbatim.
pub fn encode_header(room: u32, src_peer: u32, dst_peer: u32) -> [u8; RELAY_HEADER_LEN] {
    let mut header = [0u8; RELAY_HEADER_LEN];
    header[..4].copy_from_slice(&RELAY_MAGIC);
    header[4..8].copy_from_slice(&room.to_le_bytes());
    header[8..12].copy_from_slice(&src_peer.to_le_bytes());
    header[12..16].copy_from_slice(&dst_peer.to_le_bytes());
    header
}

/// Parse `(room, src_peer, dst_peer)`; `None` if not a relay datagram.
pub fn parse_header(datagram: &[u8]) -> Option<(u32, u32, u32)> {
    if datagram.len() < RELAY_HEADER_LEN || datagram[..4] != RELAY_MAGIC {
        return None;
    }
    Some((
        u32::from_le_bytes(datagram[4..8].try_into().unwrap()),
        u32::from_le_bytes(datagram[8..12].try_into().unwrap()),
        u32::from_le_bytes(datagram[12..16].try_into().unwrap()),
    ))
}

/// Client side: a [`Transport`] to one peer via a relay. Wraps the
/// transport that reaches the relay (usually `UdpTransport` bound to
/// the relay's address), stamps the routing header on send, and
/// strips/validates it on receive (only datagrams for our room,
/// addressed to us or broadcast, from the expected peer if pinned).
/// Stack `SecureTransport` on top for end-to-end encryption; the
/// relay then forwards ciphertext it cannot read.
pub struct RelayTransport {
    inner: Box<dyn Transport>,
    room: u32,
    my_peer: u32,
    dst_peer: u32,
    /// If set, inbound datagrams from any other src are dropped.
    expected_src: Option<u32>,
    pub dropped_foreign: u64,
}

impl RelayTransport {
    pub fn new(
        inner: Box<dyn Transport>,
        room: u32,
        my_peer: u32,
        dst_peer: u32,
    ) -> RelayTransport {
        RelayTransport {
            inner,
            room,
            my_peer,
            dst_peer,
            expected_src: Some(dst_peer),
            dropped_foreign: 0,
        }
    }

    /// Accept inbound datagrams from any room member (broadcast
    /// listeners); default pins the source to `dst_peer`.
    pub fn accept_any_src(&mut self) {
        self.expected_src = None;
    }

    pub fn set_dst_peer(&mut self, dst_peer: u32) {
        self.dst_peer = dst_peer;
        if self.expected_src.is_some() {
            self.expected_src = Some(dst_peer);
        }
    }
}

impl Transport for RelayTransport {
    fn send(&mut self, packet: &[u8]) -> Result<()> {
        let mut datagram = Vec::with_capacity(RELAY_HEADER_LEN + packet.len());
        datagram.extend_from_slice(&encode_header(self.room, self.my_peer, self.dst_peer));
        datagram.extend_from_slice(packet);
        self.inner.send(&datagram)
    }

    fn recv(&mut self) -> Option<Vec<u8>> {
        loop {
            let datagram = self.inner.recv()?;
            match parse_header(&datagram) {
                Some((room, src, dst))
                    if room == self.room
                        && (dst == self.my_peer || dst == BROADCAST)
                        && self.expected_src.map_or(true, |e| e == src) =>
                {
                    return Some(datagram[RELAY_HEADER_LEN..].to_vec());
                }
                _ => self.dropped_foreign += 1,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(port: u16) -> SocketAddr {
        SocketAddr::from(([127, 0, 0, 1], port))
    }

    fn datagram(room: u32, src: u32, dst: u32, payload: &[u8]) -> Vec<u8> {
        let mut d = encode_header(room, src, dst).to_vec();
        d.extend_from_slice(payload);
        d
    }

    fn core_with_room() -> RelayCore {
        let mut core = RelayCore::new(RelayConfig::default());
        core.join(7, 1, addr(1001), 0).unwrap();
        core.join(7, 2, addr(1002), 0).unwrap();
        core.join(7, 3, addr(1003), 0).unwrap();
        core
    }

    #[test]
    fn unicast_and_broadcast_routing() {
        let mut core = core_with_room();
        let actions = core.handle_datagram(addr(1001), &datagram(7, 1, 2, b"hi"), 0);
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0].to, addr(1002));
        let actions =
            core.handle_datagram(addr(1001), &datagram(7, 1, BROADCAST, b"all"), 0);
        assert_eq!(actions.len(), 2); // everyone except sender
        assert!(actions.iter().all(|a| a.to != addr(1001)));
    }

    #[test]
    fn spoofed_unknown_and_malformed_dropped() {
        let mut core = core_with_room();
        // Right peer id, wrong endpoint: spoof attempt.
        assert!(core
            .handle_datagram(addr(9999), &datagram(7, 1, 2, b"x"), 0)
            .is_empty());
        assert_eq!(core.stats().dropped_spoofed_source, 1);
        // Unknown room / peer / destination.
        assert!(core.handle_datagram(addr(1001), &datagram(8, 1, 2, b"x"), 0).is_empty());
        assert!(core.handle_datagram(addr(1001), &datagram(7, 9, 2, b"x"), 0).is_empty());
        assert!(core.handle_datagram(addr(1001), &datagram(7, 1, 9, b"x"), 0).is_empty());
        // Garbage.
        assert!(core.handle_datagram(addr(1001), b"not a relay packet", 0).is_empty());
        assert_eq!(core.stats().dropped_malformed, 1);
        // Self-delivery suppressed.
        assert!(core.handle_datagram(addr(1001), &datagram(7, 1, 1, b"x"), 0).is_empty());
    }

    #[test]
    fn rooms_are_isolated() {
        let mut core = core_with_room();
        core.join(8, 1, addr(2001), 0).unwrap();
        // Peer 1 of room 7 cannot reach room 8 by naming it: it is
        // not a member there from this endpoint.
        assert!(core.handle_datagram(addr(1001), &datagram(8, 1, 1, b"x"), 0).is_empty());
    }

    #[test]
    fn bandwidth_limit_drops_excess() {
        let cfg = RelayConfig {
            peer_bytes_per_sec: 1000,
            peer_burst_bytes: 1000,
            ..RelayConfig::default()
        };
        let mut core = RelayCore::new(cfg);
        core.join(1, 1, addr(1001), 0).unwrap();
        core.join(1, 2, addr(1002), 0).unwrap();
        let pkt = datagram(1, 1, 2, &[0u8; 484]); // 500 bytes on wire
        assert_eq!(core.handle_datagram(addr(1001), &pkt, 0).len(), 1);
        assert_eq!(core.handle_datagram(addr(1001), &pkt, 0).len(), 1);
        assert!(core.handle_datagram(addr(1001), &pkt, 0).is_empty()); // burst spent
        assert_eq!(core.stats().dropped_rate_limited, 1);
        // One second later the bucket has refilled.
        assert_eq!(core.handle_datagram(addr(1001), &pkt, 1000).len(), 1);
    }

    #[test]
    fn broadcast_charged_per_copy_against_room_cap() {
        let cfg = RelayConfig {
            peer_bytes_per_sec: 0,
            room_bytes_per_sec: 1000,
            room_burst_bytes: 1000,
            global_bytes_per_sec: 0,
            ..RelayConfig::default()
        };
        let mut core = RelayCore::new(cfg);
        for peer in 1..=4u32 {
            core.join(1, peer, addr(1000 + peer as u16), 0).unwrap();
        }
        let pkt = datagram(1, 1, BROADCAST, &[0u8; 484]); // 500 B × 3 copies
        let actions = core.handle_datagram(addr(1001), &pkt, 0);
        assert_eq!(actions.len(), 2); // room cap pays for 2 copies
    }

    #[test]
    fn peer_timeout_and_limits() {
        let cfg = RelayConfig {
            max_peers_per_room: 2,
            peer_timeout_ms: 1000,
            ..RelayConfig::default()
        };
        let mut core = RelayCore::new(cfg);
        core.join(1, 1, addr(1001), 0).unwrap();
        core.join(1, 2, addr(1002), 0).unwrap();
        assert!(core.join(1, 3, addr(1003), 0).is_err());
        assert!(core.join(1, 0, addr(1003), 0).is_err()); // broadcast id
        // Peer 1 stays active, peer 2 goes silent and is evicted.
        core.handle_datagram(addr(1001), &datagram(1, 1, 2, b"x"), 900);
        assert_eq!(core.tick(1500), 1);
        assert_eq!(core.peer_count(1), 1);
        core.leave(1, 1);
        assert_eq!(core.room_count(), 0);
    }

    #[test]
    fn oversize_dropped() {
        let mut core = core_with_room();
        let big = datagram(7, 1, 2, &vec![0u8; 2000]);
        assert!(core.handle_datagram(addr(1001), &big, 0).is_empty());
        assert_eq!(core.stats().dropped_oversize, 1);
    }
}
