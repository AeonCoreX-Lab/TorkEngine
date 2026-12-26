//! Wire format. All integers little-endian.
//!
//! Data packet (14-byte header + payload):
//! ```text
//! [0]      kind = 1
//! [1]      flags: bit 0 = reliable channel
//! [2..6]   seq        u32  per-packet sequence (reliable and unreliable
//!                          channels have independent sequence spaces)
//! [6..10]  msg_id     u32  per-message id within its channel
//! [10..12] frag_index u16
//! [12..14] frag_count u16  (>= 1; an empty message is one empty fragment)
//! [14..]   payload
//! ```
//!
//! Ack packet (9 bytes): selective acknowledgement for the reliable channel.
//! ```text
//! [0]    kind = 2
//! [1..5] ack_seq  u32  highest reliable seq received
//! [5..9] bitfield u32  bit i set => seq (ack_seq - 1 - i) was received
//! ```
//! A received seq older than the 32-bit window is acknowledged with its own
//! ack packet (`ack_seq` = that seq, bitfield = 0), so retransmissions of
//! very old packets are still confirmed.
//!
//! Ping (kind = 3) / Pong (kind = 4): 5 bytes, `[0] kind, [1..5] nonce u32`.
//! The pong echoes the nonce so the sender can measure round-trip time.

use crate::error::{NetError, Result};

pub const KIND_DATA: u8 = 1;
pub const KIND_ACK: u8 = 2;
pub const KIND_PING: u8 = 3;
pub const KIND_PONG: u8 = 4;

pub const DATA_HEADER_LEN: usize = 14;
pub const ACK_LEN: usize = 9;
pub const PING_LEN: usize = 5;

const FLAG_RELIABLE: u8 = 0b0000_0001;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Packet {
    Data {
        reliable: bool,
        seq: u32,
        msg_id: u32,
        frag_index: u16,
        frag_count: u16,
        payload: Vec<u8>,
    },
    Ack {
        ack_seq: u32,
        bitfield: u32,
    },
    Ping {
        nonce: u32,
    },
    Pong {
        nonce: u32,
    },
}

impl Packet {
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Packet::Data {
                reliable,
                seq,
                msg_id,
                frag_index,
                frag_count,
                payload,
            } => {
                let mut out = Vec::with_capacity(DATA_HEADER_LEN + payload.len());
                out.push(KIND_DATA);
                out.push(if *reliable { FLAG_RELIABLE } else { 0 });
                out.extend_from_slice(&seq.to_le_bytes());
                out.extend_from_slice(&msg_id.to_le_bytes());
                out.extend_from_slice(&frag_index.to_le_bytes());
                out.extend_from_slice(&frag_count.to_le_bytes());
                out.extend_from_slice(payload);
                out
            }
            Packet::Ack { ack_seq, bitfield } => {
                let mut out = Vec::with_capacity(ACK_LEN);
                out.push(KIND_ACK);
                out.extend_from_slice(&ack_seq.to_le_bytes());
                out.extend_from_slice(&bitfield.to_le_bytes());
                out
            }
            Packet::Ping { nonce } => encode_ping(KIND_PING, *nonce),
            Packet::Pong { nonce } => encode_ping(KIND_PONG, *nonce),
        }
    }

    pub fn decode(bytes: &[u8]) -> Result<Packet> {
        let kind = *bytes.first().ok_or(NetError::Malformed("empty packet"))?;
        match kind {
            KIND_DATA => {
                if bytes.len() < DATA_HEADER_LEN {
                    return Err(NetError::Malformed("data packet shorter than header"));
                }
                let reliable = bytes[1] & FLAG_RELIABLE != 0;
                let seq = u32::from_le_bytes(bytes[2..6].try_into().unwrap());
                let msg_id = u32::from_le_bytes(bytes[6..10].try_into().unwrap());
                let frag_index = u16::from_le_bytes(bytes[10..12].try_into().unwrap());
                let frag_count = u16::from_le_bytes(bytes[12..14].try_into().unwrap());
                if frag_count == 0 {
                    return Err(NetError::Malformed("frag_count is zero"));
                }
                if frag_index >= frag_count {
                    return Err(NetError::Malformed("frag_index >= frag_count"));
                }
                Ok(Packet::Data {
                    reliable,
                    seq,
                    msg_id,
                    frag_index,
                    frag_count,
                    payload: bytes[DATA_HEADER_LEN..].to_vec(),
                })
            }
            KIND_ACK => {
                if bytes.len() != ACK_LEN {
                    return Err(NetError::Malformed("ack packet wrong length"));
                }
                Ok(Packet::Ack {
                    ack_seq: u32::from_le_bytes(bytes[1..5].try_into().unwrap()),
                    bitfield: u32::from_le_bytes(bytes[5..9].try_into().unwrap()),
                })
            }
            KIND_PING | KIND_PONG => {
                if bytes.len() != PING_LEN {
                    return Err(NetError::Malformed("ping/pong wrong length"));
                }
                let nonce = u32::from_le_bytes(bytes[1..5].try_into().unwrap());
                if kind == KIND_PING {
                    Ok(Packet::Ping { nonce })
                } else {
                    Ok(Packet::Pong { nonce })
                }
            }
            _ => Err(NetError::Malformed("unknown packet kind")),
        }
    }
}

fn encode_ping(kind: u8, nonce: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(PING_LEN);
    out.push(kind);
    out.extend_from_slice(&nonce.to_le_bytes());
    out
}

/// True if `seq` is covered by an ack (`ack_seq` itself or its bitfield).
pub fn ack_covers(ack_seq: u32, bitfield: u32, seq: u32) -> bool {
    if seq == ack_seq {
        return true;
    }
    let behind = ack_seq.wrapping_sub(seq);
    (1..=32).contains(&behind) && (bitfield >> (behind - 1)) & 1 == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_roundtrip() {
        let p = Packet::Data {
            reliable: true,
            seq: u32::MAX - 3,
            msg_id: 42,
            frag_index: 2,
            frag_count: 5,
            payload: b"hello".to_vec(),
        };
        assert_eq!(Packet::decode(&p.encode()).unwrap(), p);
    }

    #[test]
    fn ack_and_ping_roundtrip() {
        let ack = Packet::Ack {
            ack_seq: 100,
            bitfield: 0b1010,
        };
        assert_eq!(Packet::decode(&ack.encode()).unwrap(), ack);
        let ping = Packet::Ping { nonce: 7 };
        assert_eq!(Packet::decode(&ping.encode()).unwrap(), ping);
        let pong = Packet::Pong { nonce: 7 };
        assert_eq!(Packet::decode(&pong.encode()).unwrap(), pong);
    }

    #[test]
    fn malformed_rejected() {
        assert!(Packet::decode(&[]).is_err());
        assert!(Packet::decode(&[99, 1, 2, 3]).is_err());
        assert!(Packet::decode(&[KIND_DATA, 1, 2]).is_err());
        assert!(Packet::decode(&[KIND_ACK, 1, 2]).is_err());
        // frag_index >= frag_count
        let bad = Packet::Data {
            reliable: true,
            seq: 0,
            msg_id: 0,
            frag_index: 3,
            frag_count: 3,
            payload: vec![],
        };
        assert!(Packet::decode(&bad.encode()).is_err());
    }

    #[test]
    fn ack_coverage() {
        // ack_seq=100, bits for 99 and 97 set.
        let bf = 0b0101u32;
        assert!(ack_covers(100, bf, 100));
        assert!(ack_covers(100, bf, 99));
        assert!(!ack_covers(100, bf, 98));
        assert!(ack_covers(100, bf, 97));
        assert!(!ack_covers(100, bf, 101));
        assert!(!ack_covers(100, bf, 60)); // outside 32-bit window
        // Across the wrap: ack_seq=1, bit0 => seq 0, bit1 => u32::MAX.
        assert!(ack_covers(1, 0b11, 0));
        assert!(ack_covers(1, 0b11, u32::MAX));
        assert!(!ack_covers(1, 0b11, u32::MAX - 1));
    }
}
