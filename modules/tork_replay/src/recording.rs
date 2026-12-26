//! Match replay recording: input/state stream encode/decode.
//!
//! A replay is an append-only stream of records — player inputs,
//! periodic state snapshots, and markers (round start, plant, …) —
//! serialised to a compact binary form and back, losslessly at the
//! record level (floats are quantised: positions to millimetres,
//! angles to millidegrees, which is below gameplay significance).
//!
//! Recording *both* inputs and snapshots is deliberate: inputs let a
//! deterministic simulation re-simulate the match; snapshots let an
//! observer seek and render without re-simulating from tick zero,
//! and let a viewer verify the re-simulation has not diverged.
//!
//! Format (all integers varint unless noted):
//! ```text
//! header:  magic "TORKRPLY" | version u16 LE | tick_rate | record_count
//! records: tag byte + payload, per record kind
//! trailer: crc32 u32 LE over everything before it
//! ```
//! Decoding validates magic, version and CRC before trusting any
//! record, and every field read is bounds-checked: a corrupt or
//! tampered file yields [`ReplayError`], never a panic or a
//! half-parsed replay.
//!
//! Honest limits: this is the stream format and in-memory model, not
//! a file manager — compression, streaming from disk, and seeking
//! indices for multi-hour files are above this layer (records are
//! held in memory; a 40-minute match at 128 Hz of inputs + 10 Hz
//! snapshots is tens of megabytes uncompressed, so a production
//! writer would chunk and compress). Re-simulation determinism is
//! the simulation's property, not this format's.

use crate::codec::{crc32, dequantize, quantize, write_ivarint, write_uvarint, Reader};

pub const MAGIC: &[u8; 8] = b"TORKRPLY";
pub const FORMAT_VERSION: u16 = 1;

const TAG_INPUT: u8 = 1;
const TAG_SNAPSHOT: u8 = 2;
const TAG_MARKER: u8 = 3;

/// Position quantisation: millimetres.
const POS_SCALE: f32 = 1000.0;
/// Angle quantisation: millidegrees.
const ANGLE_SCALE: f32 = 1000.0;

/// One entity's state in a snapshot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EntityState {
    pub id: u32,
    pub position: [f32; 3],
    pub yaw_deg: f32,
    pub health: u16,
}

/// One record in the replay stream.
#[derive(Clone, Debug, PartialEq)]
pub enum Record {
    /// A player's input for one tick. `move_x`/`move_y` are -127..=127
    /// strafe/forward axes; `buttons` is a game-defined bitfield.
    Input {
        player: u32,
        tick: u64,
        buttons: u32,
        move_x: i8,
        move_y: i8,
        yaw_deg: f32,
        pitch_deg: f32,
    },
    /// Authoritative state of all entities at `tick`.
    Snapshot {
        tick: u64,
        entities: Vec<EntityState>,
    },
    /// Named timeline marker for observer UI (e.g. "round_start").
    Marker { tick: u64, label: String },
}

impl Record {
    pub fn tick(&self) -> u64 {
        match self {
            Record::Input { tick, .. }
            | Record::Snapshot { tick, .. }
            | Record::Marker { tick, .. } => *tick,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplayError {
    BadMagic,
    UnsupportedVersion(u16),
    /// CRC mismatch: file is corrupt or tampered with.
    ChecksumMismatch,
    /// Ran out of bytes mid-record, or trailing garbage.
    Truncated,
    /// Unknown record tag or invalid field (e.g. non-UTF8 marker).
    Malformed,
}

impl std::fmt::Display for ReplayError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReplayError::BadMagic => write!(f, "not a TorkEngine replay (bad magic)"),
            ReplayError::UnsupportedVersion(v) => write!(f, "unsupported replay version {v}"),
            ReplayError::ChecksumMismatch => write!(f, "replay checksum mismatch"),
            ReplayError::Truncated => write!(f, "replay file truncated"),
            ReplayError::Malformed => write!(f, "replay record malformed"),
        }
    }
}

impl std::error::Error for ReplayError {}

/// Records a match: push records as they happen, then [`Recorder::encode`].
#[derive(Clone, Debug)]
pub struct Recorder {
    tick_rate: u32,
    records: Vec<Record>,
}

impl Recorder {
    pub fn new(tick_rate: u32) -> Self {
        Recorder {
            tick_rate,
            records: Vec::new(),
        }
    }

    pub fn push(&mut self, record: Record) {
        self.records.push(record);
    }

    pub fn record_count(&self) -> usize {
        self.records.len()
    }

    /// Serialise the whole replay. Deterministic: same records, same
    /// bytes.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
        write_uvarint(&mut out, self.tick_rate as u64);
        write_uvarint(&mut out, self.records.len() as u64);
        for record in &self.records {
            encode_record(&mut out, record);
        }
        let crc = crc32(&out);
        out.extend_from_slice(&crc.to_le_bytes());
        out
    }
}

fn encode_record(out: &mut Vec<u8>, record: &Record) {
    match record {
        Record::Input {
            player,
            tick,
            buttons,
            move_x,
            move_y,
            yaw_deg,
            pitch_deg,
        } => {
            out.push(TAG_INPUT);
            write_uvarint(out, *player as u64);
            write_uvarint(out, *tick);
            write_uvarint(out, *buttons as u64);
            write_ivarint(out, *move_x as i64);
            write_ivarint(out, *move_y as i64);
            write_ivarint(out, quantize(*yaw_deg, ANGLE_SCALE));
            write_ivarint(out, quantize(*pitch_deg, ANGLE_SCALE));
        }
        Record::Snapshot { tick, entities } => {
            out.push(TAG_SNAPSHOT);
            write_uvarint(out, *tick);
            write_uvarint(out, entities.len() as u64);
            for e in entities {
                write_uvarint(out, e.id as u64);
                for axis in e.position {
                    write_ivarint(out, quantize(axis, POS_SCALE));
                }
                write_ivarint(out, quantize(e.yaw_deg, ANGLE_SCALE));
                write_uvarint(out, e.health as u64);
            }
        }
        Record::Marker { tick, label } => {
            out.push(TAG_MARKER);
            write_uvarint(out, *tick);
            write_uvarint(out, label.len() as u64);
            out.extend_from_slice(label.as_bytes());
        }
    }
}

/// A decoded replay, ready for observer playback.
#[derive(Clone, Debug, PartialEq)]
pub struct Replay {
    pub tick_rate: u32,
    pub records: Vec<Record>,
}

impl Replay {
    /// Decode and validate a replay file's bytes.
    pub fn decode(bytes: &[u8]) -> Result<Replay, ReplayError> {
        if bytes.len() < MAGIC.len() + 2 + 4 {
            return Err(ReplayError::Truncated);
        }
        if &bytes[..MAGIC.len()] != MAGIC {
            return Err(ReplayError::BadMagic);
        }
        let version = u16::from_le_bytes([bytes[8], bytes[9]]);
        if version != FORMAT_VERSION {
            return Err(ReplayError::UnsupportedVersion(version));
        }
        let (body, trailer) = bytes.split_at(bytes.len() - 4);
        let stored_crc = u32::from_le_bytes([trailer[0], trailer[1], trailer[2], trailer[3]]);
        if crc32(body) != stored_crc {
            return Err(ReplayError::ChecksumMismatch);
        }

        let mut reader = Reader::new(&body[10..]);
        let tick_rate = reader.read_uvarint().ok_or(ReplayError::Truncated)? as u32;
        let count = reader.read_uvarint().ok_or(ReplayError::Truncated)?;
        // Cap pre-allocation by remaining bytes so a corrupt count
        // cannot force a huge allocation (CRC already passed, but
        // defence in depth is cheap).
        let mut records = Vec::with_capacity((count as usize).min(reader.remaining() + 1));
        for _ in 0..count {
            records.push(decode_record(&mut reader)?);
        }
        if !reader.is_empty() {
            return Err(ReplayError::Malformed); // trailing garbage
        }
        Ok(Replay { tick_rate, records })
    }

    /// Highest tick in the replay (0 if empty).
    pub fn duration_ticks(&self) -> u64 {
        self.records.iter().map(|r| r.tick()).max().unwrap_or(0)
    }

    /// All inputs stamped for `tick` (for re-simulation stepping).
    pub fn inputs_at(&self, tick: u64) -> Vec<&Record> {
        self.records
            .iter()
            .filter(|r| matches!(r, Record::Input { tick: t, .. } if *t == tick))
            .collect()
    }

    /// Latest snapshot at or before `tick` (observer seek target).
    pub fn snapshot_at_or_before(&self, tick: u64) -> Option<&Record> {
        self.records
            .iter()
            .filter(|r| matches!(r, Record::Snapshot { tick: t, .. } if *t <= tick))
            .max_by_key(|r| r.tick())
    }

    /// All markers, in stream order.
    pub fn markers(&self) -> Vec<(u64, &str)> {
        self.records
            .iter()
            .filter_map(|r| match r {
                Record::Marker { tick, label } => Some((*tick, label.as_str())),
                _ => None,
            })
            .collect()
    }
}

fn decode_record(reader: &mut Reader) -> Result<Record, ReplayError> {
    let tag = reader.read_byte().ok_or(ReplayError::Truncated)?;
    match tag {
        TAG_INPUT => {
            let player = reader.read_uvarint().ok_or(ReplayError::Truncated)? as u32;
            let tick = reader.read_uvarint().ok_or(ReplayError::Truncated)?;
            let buttons = reader.read_uvarint().ok_or(ReplayError::Truncated)? as u32;
            let move_x = reader.read_ivarint().ok_or(ReplayError::Truncated)?;
            let move_y = reader.read_ivarint().ok_or(ReplayError::Truncated)?;
            let yaw = reader.read_ivarint().ok_or(ReplayError::Truncated)?;
            let pitch = reader.read_ivarint().ok_or(ReplayError::Truncated)?;
            if !(-127..=127).contains(&move_x) || !(-127..=127).contains(&move_y) {
                return Err(ReplayError::Malformed);
            }
            Ok(Record::Input {
                player,
                tick,
                buttons,
                move_x: move_x as i8,
                move_y: move_y as i8,
                yaw_deg: dequantize(yaw, ANGLE_SCALE),
                pitch_deg: dequantize(pitch, ANGLE_SCALE),
            })
        }
        TAG_SNAPSHOT => {
            let tick = reader.read_uvarint().ok_or(ReplayError::Truncated)?;
            let count = reader.read_uvarint().ok_or(ReplayError::Truncated)?;
            let mut entities =
                Vec::with_capacity((count as usize).min(reader.remaining() + 1));
            for _ in 0..count {
                let id = reader.read_uvarint().ok_or(ReplayError::Truncated)? as u32;
                let mut position = [0.0f32; 3];
                for axis in &mut position {
                    let q = reader.read_ivarint().ok_or(ReplayError::Truncated)?;
                    *axis = dequantize(q, POS_SCALE);
                }
                let yaw = reader.read_ivarint().ok_or(ReplayError::Truncated)?;
                let health = reader.read_uvarint().ok_or(ReplayError::Truncated)?;
                if health > u16::MAX as u64 {
                    return Err(ReplayError::Malformed);
                }
                entities.push(EntityState {
                    id,
                    position,
                    yaw_deg: dequantize(yaw, ANGLE_SCALE),
                    health: health as u16,
                });
            }
            Ok(Record::Snapshot { tick, entities })
        }
        TAG_MARKER => {
            let tick = reader.read_uvarint().ok_or(ReplayError::Truncated)?;
            let len = reader.read_uvarint().ok_or(ReplayError::Truncated)? as usize;
            let bytes = reader.read_exact(len).ok_or(ReplayError::Truncated)?;
            let label = std::str::from_utf8(bytes)
                .map_err(|_| ReplayError::Malformed)?
                .to_string();
            Ok(Record::Marker { tick, label })
        }
        _ => Err(ReplayError::Malformed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_recorder() -> Recorder {
        let mut rec = Recorder::new(128);
        rec.push(Record::Marker {
            tick: 0,
            label: "round_start".to_string(),
        });
        for tick in 0..10u64 {
            rec.push(Record::Input {
                player: 1,
                tick,
                buttons: 0b101,
                move_x: 127,
                move_y: -64,
                yaw_deg: 45.25,
                pitch_deg: -12.5,
            });
        }
        rec.push(Record::Snapshot {
            tick: 10,
            entities: vec![
                EntityState {
                    id: 1,
                    position: [1.234, 0.0, -56.789],
                    yaw_deg: 90.0,
                    health: 100,
                },
                EntityState {
                    id: 2,
                    position: [10.0, 1.6, 10.0],
                    yaw_deg: -179.999,
                    health: 37,
                },
            ],
        });
        rec.push(Record::Marker {
            tick: 10,
            label: "plant".to_string(),
        });
        rec
    }

    #[test]
    fn encode_decode_round_trip() {
        let rec = sample_recorder();
        let bytes = rec.encode();
        let replay = Replay::decode(&bytes).unwrap();
        assert_eq!(replay.tick_rate, 128);
        assert_eq!(replay.records.len(), rec.record_count());
        // Quantised floats round-trip to the millimetre/millidegree.
        match &replay.records[11] {
            Record::Snapshot { tick, entities } => {
                assert_eq!(*tick, 10);
                assert_eq!(entities[0].position, [1.234, 0.0, -56.789]);
                assert_eq!(entities[1].yaw_deg, -179.999);
                assert_eq!(entities[1].health, 37);
            }
            other => panic!("expected snapshot, got {other:?}"),
        }
        match &replay.records[1] {
            Record::Input {
                player,
                buttons,
                move_x,
                yaw_deg,
                ..
            } => {
                assert_eq!(*player, 1);
                assert_eq!(*buttons, 0b101);
                assert_eq!(*move_x, 127);
                assert_eq!(*yaw_deg, 45.25);
            }
            other => panic!("expected input, got {other:?}"),
        }
        // Encoding is deterministic.
        assert_eq!(rec.encode(), bytes);
        // Empty replay round-trips too.
        let empty = Replay::decode(&Recorder::new(128).encode()).unwrap();
        assert!(empty.records.is_empty());
        assert_eq!(empty.duration_ticks(), 0);
    }

    #[test]
    fn playback_queries() {
        let replay = Replay::decode(&sample_recorder().encode()).unwrap();
        assert_eq!(replay.duration_ticks(), 10);
        assert_eq!(replay.inputs_at(5).len(), 1);
        assert_eq!(replay.inputs_at(999).len(), 0);
        assert!(replay.snapshot_at_or_before(9).is_none());
        assert!(matches!(
            replay.snapshot_at_or_before(10),
            Some(Record::Snapshot { tick: 10, .. })
        ));
        assert_eq!(
            replay.markers(),
            vec![(0, "round_start"), (10, "plant")]
        );
    }

    #[test]
    fn corrupt_files_are_rejected_not_panicked() {
        let bytes = sample_recorder().encode();
        // Flip a payload byte: CRC catches it.
        let mut tampered = bytes.clone();
        tampered[20] ^= 0xFF;
        assert_eq!(
            Replay::decode(&tampered),
            Err(ReplayError::ChecksumMismatch)
        );
        // Truncation.
        assert!(Replay::decode(&bytes[..bytes.len() / 2]).is_err());
        assert_eq!(Replay::decode(&[]), Err(ReplayError::Truncated));
        // Wrong magic (with length intact).
        let mut wrong = bytes.clone();
        wrong[0] = b'X';
        assert_eq!(Replay::decode(&wrong), Err(ReplayError::BadMagic));
        // Future version.
        let mut future = bytes;
        future[8] = 99;
        assert_eq!(
            Replay::decode(&future),
            Err(ReplayError::UnsupportedVersion(99))
        );
    }

    #[test]
    fn large_stream_round_trip() {
        // One minute at 128 Hz, 10 players of inputs.
        let mut rec = Recorder::new(128);
        for tick in 0..(128 * 60u64) {
            for player in 0..10u32 {
                rec.push(Record::Input {
                    player,
                    tick,
                    buttons: (tick as u32) & 0xFF,
                    move_x: ((tick % 255) as i32 - 127) as i8,
                    move_y: 0,
                    yaw_deg: (tick % 360) as f32,
                    pitch_deg: 0.0,
                });
            }
        }
        let bytes = rec.encode();
        let replay = Replay::decode(&bytes).unwrap();
        assert_eq!(replay.records.len(), 128 * 60 * 10);
        assert_eq!(replay.duration_ticks(), 128 * 60 - 1);
        assert_eq!(replay.inputs_at(1000).len(), 10);
    }
}
