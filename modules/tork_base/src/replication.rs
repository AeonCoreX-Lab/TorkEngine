//! Dirty-flag delta replication.
//!
//! Base/creature state is a set of entries (entity id -> field id ->
//! value). Mutating a field marks only that field dirty — and only
//! if the value actually changed. [`ReplicationState::encode_delta`]
//! serialises *only* dirty fields plus removal tombstones into a
//! compact binary packet and clears the flags; an unchanged world
//! encodes to a header-only packet. A replica applies the packet
//! with [`ReplicationState::apply_delta`] and converges to the same
//! state. Full snapshots ([`ReplicationState::encode_full`]) use the
//! same format for late joiners.
//!
//! Wire format (all integers LEB128 varints, signed values zigzag):
//! `magic "TKD1" | op_count | ops… | fnv1a32 checksum (LE)` where an
//! op is `1=upsert id field_count (field_id value)…` or
//! `2=remove id`. Decoding never panics on malformed input.

use std::collections::{BTreeMap, BTreeSet};

pub type EntityId = u64;
pub type FieldId = u16;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Int(i64),
    Float(f32),
    Bool(bool),
    Text(String),
    Vec3([f32; 3]),
}

impl Value {
    /// Bit-exact equality (so NaN == NaN and -0.0 != 0.0 for dirty
    /// checking: re-setting the identical bits is not a change).
    fn same_bits(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Float(a), Value::Float(b)) => a.to_bits() == b.to_bits(),
            (Value::Vec3(a), Value::Vec3(b)) => {
                a.iter().zip(b.iter()).all(|(x, y)| x.to_bits() == y.to_bits())
            }
            _ => self == other,
        }
    }

    fn tag(&self) -> u8 {
        match self {
            Value::Int(_) => 0,
            Value::Float(_) => 1,
            Value::Bool(_) => 2,
            Value::Text(_) => 3,
            Value::Vec3(_) => 4,
        }
    }
}

/// One decoded replication operation.
#[derive(Debug, Clone, PartialEq)]
pub enum DeltaOp {
    Upsert {
        id: EntityId,
        fields: Vec<(FieldId, Value)>,
    },
    Remove {
        id: EntityId,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeError {
    BadMagic,
    Truncated,
    BadChecksum,
    BadTag,
    BadUtf8,
    TrailingBytes,
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "delta decode error: {:?}", self)
    }
}

impl std::error::Error for DecodeError {}

const MAGIC: &[u8; 4] = b"TKD1";

#[derive(Debug, Default, Clone)]
pub struct ReplicationState {
    entries: BTreeMap<EntityId, BTreeMap<FieldId, Value>>,
    dirty: BTreeMap<EntityId, BTreeSet<FieldId>>,
    tombstones: BTreeSet<EntityId>,
}

impl ReplicationState {
    pub fn new() -> ReplicationState {
        ReplicationState::default()
    }

    pub fn entry_count(&self) -> usize {
        self.entries.len()
    }

    pub fn get(&self, id: EntityId, field: FieldId) -> Option<&Value> {
        self.entries.get(&id).and_then(|e| e.get(&field))
    }

    pub fn contains(&self, id: EntityId) -> bool {
        self.entries.contains_key(&id)
    }

    /// Entries with at least one dirty field, plus tombstones.
    pub fn dirty_count(&self) -> usize {
        self.dirty.values().filter(|s| !s.is_empty()).count() + self.tombstones.len()
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty_count() > 0
    }

    /// Set a field. Marks it dirty only when the value changed
    /// (bit-exact). Returns true if it changed.
    pub fn set_field(&mut self, id: EntityId, field: FieldId, value: Value) -> bool {
        self.tombstones.remove(&id);
        let entry = self.entries.entry(id).or_default();
        if let Some(existing) = entry.get(&field) {
            if existing.same_bits(&value) {
                return false;
            }
        }
        entry.insert(field, value);
        self.dirty.entry(id).or_default().insert(field);
        true
    }

    /// Remove an entry, leaving a tombstone for the next delta.
    /// Removing a non-existent entry is a no-op (no tombstone).
    pub fn remove_entry(&mut self, id: EntityId) -> bool {
        if self.entries.remove(&id).is_some() {
            self.dirty.remove(&id);
            self.tombstones.insert(id);
            true
        } else {
            false
        }
    }

    /// Encode only changed entries/fields and clear dirty flags.
    pub fn encode_delta(&mut self) -> Vec<u8> {
        let mut ops: Vec<DeltaOp> = Vec::new();
        for (id, fields) in &self.dirty {
            if let Some(entry) = self.entries.get(id) {
                let changed: Vec<(FieldId, Value)> = fields
                    .iter()
                    .filter_map(|f| entry.get(f).map(|v| (*f, v.clone())))
                    .collect();
                if !changed.is_empty() {
                    ops.push(DeltaOp::Upsert {
                        id: *id,
                        fields: changed,
                    });
                }
            }
        }
        for id in &self.tombstones {
            ops.push(DeltaOp::Remove { id: *id });
        }
        self.dirty.clear();
        self.tombstones.clear();
        encode_ops(&ops)
    }

    /// Encode every entry (late-joiner snapshot). Does not clear
    /// dirty flags: pending deltas still go out afterwards.
    pub fn encode_full(&self) -> Vec<u8> {
        let ops: Vec<DeltaOp> = self
            .entries
            .iter()
            .map(|(id, entry)| DeltaOp::Upsert {
                id: *id,
                fields: entry.iter().map(|(f, v)| (*f, v.clone())).collect(),
            })
            .collect();
        encode_ops(&ops)
    }

    /// Apply a delta packet from a peer. Applied state is *not*
    /// marked dirty (replicas do not echo). Returns ops applied.
    pub fn apply_delta(&mut self, bytes: &[u8]) -> Result<usize, DecodeError> {
        let ops = decode_ops(bytes)?;
        let count = ops.len();
        for op in ops {
            match op {
                DeltaOp::Upsert { id, fields } => {
                    self.tombstones.remove(&id);
                    let entry = self.entries.entry(id).or_default();
                    for (field, value) in fields {
                        entry.insert(field, value);
                    }
                    self.dirty.remove(&id);
                }
                DeltaOp::Remove { id } => {
                    self.entries.remove(&id);
                    self.dirty.remove(&id);
                    self.tombstones.remove(&id);
                }
            }
        }
        Ok(count)
    }

    /// Structural equality of replicated content (ignores dirty
    /// flags) — the convergence check tests and debug UI want.
    pub fn content_eq(&self, other: &ReplicationState) -> bool {
        self.entries == other.entries
    }
}

// ---------------------------------------------------------------------
// Encoding helpers
// ---------------------------------------------------------------------

fn fnv1a32(bytes: &[u8]) -> u32 {
    let mut hash: u32 = 0x811C_9DC5;
    for &b in bytes {
        hash ^= b as u32;
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

fn write_varint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let byte = (v & 0x7F) as u8;
        v >>= 7;
        if v == 0 {
            out.push(byte);
            break;
        }
        out.push(byte | 0x80);
    }
}

fn write_zigzag(out: &mut Vec<u8>, v: i64) {
    write_varint(out, ((v << 1) ^ (v >> 63)) as u64);
}

fn write_value(out: &mut Vec<u8>, value: &Value) {
    out.push(value.tag());
    match value {
        Value::Int(v) => write_zigzag(out, *v),
        Value::Float(v) => out.extend_from_slice(&v.to_bits().to_le_bytes()),
        Value::Bool(v) => out.push(if *v { 1 } else { 0 }),
        Value::Text(s) => {
            write_varint(out, s.len() as u64);
            out.extend_from_slice(s.as_bytes());
        }
        Value::Vec3(v) => {
            for c in v {
                out.extend_from_slice(&c.to_bits().to_le_bytes());
            }
        }
    }
}

fn encode_ops(ops: &[DeltaOp]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    write_varint(&mut out, ops.len() as u64);
    for op in ops {
        match op {
            DeltaOp::Upsert { id, fields } => {
                out.push(1);
                write_varint(&mut out, *id);
                write_varint(&mut out, fields.len() as u64);
                for (field, value) in fields {
                    write_varint(&mut out, *field as u64);
                    write_value(&mut out, value);
                }
            }
            DeltaOp::Remove { id } => {
                out.push(2);
                write_varint(&mut out, *id);
            }
        }
    }
    let checksum = fnv1a32(&out);
    out.extend_from_slice(&checksum.to_le_bytes());
    out
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn byte(&mut self) -> Result<u8, DecodeError> {
        let b = *self.bytes.get(self.pos).ok_or(DecodeError::Truncated)?;
        self.pos += 1;
        Ok(b)
    }

    fn varint(&mut self) -> Result<u64, DecodeError> {
        let mut result: u64 = 0;
        let mut shift = 0;
        loop {
            let b = self.byte()?;
            if shift >= 64 {
                return Err(DecodeError::BadTag);
            }
            result |= ((b & 0x7F) as u64) << shift;
            if b & 0x80 == 0 {
                return Ok(result);
            }
            shift += 7;
        }
    }

    fn zigzag(&mut self) -> Result<i64, DecodeError> {
        let v = self.varint()?;
        Ok(((v >> 1) as i64) ^ -((v & 1) as i64))
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        let end = self.pos.checked_add(n).ok_or(DecodeError::Truncated)?;
        let slice = self.bytes.get(self.pos..end).ok_or(DecodeError::Truncated)?;
        self.pos = end;
        Ok(slice)
    }

    fn f32(&mut self) -> Result<f32, DecodeError> {
        let b = self.take(4)?;
        Ok(f32::from_bits(u32::from_le_bytes([b[0], b[1], b[2], b[3]])))
    }

    fn value(&mut self) -> Result<Value, DecodeError> {
        match self.byte()? {
            0 => Ok(Value::Int(self.zigzag()?)),
            1 => Ok(Value::Float(self.f32()?)),
            2 => Ok(Value::Bool(self.byte()? != 0)),
            3 => {
                let len = self.varint()? as usize;
                let bytes = self.take(len)?;
                let s = std::str::from_utf8(bytes).map_err(|_| DecodeError::BadUtf8)?;
                Ok(Value::Text(s.to_string()))
            }
            4 => Ok(Value::Vec3([self.f32()?, self.f32()?, self.f32()?])),
            _ => Err(DecodeError::BadTag),
        }
    }
}

/// Decode a delta/snapshot packet without applying it.
pub fn decode_ops(bytes: &[u8]) -> Result<Vec<DeltaOp>, DecodeError> {
    if bytes.len() < MAGIC.len() + 4 {
        return Err(DecodeError::Truncated);
    }
    if &bytes[..4] != MAGIC {
        return Err(DecodeError::BadMagic);
    }
    let (body, checksum_bytes) = bytes.split_at(bytes.len() - 4);
    let expected = u32::from_le_bytes([
        checksum_bytes[0],
        checksum_bytes[1],
        checksum_bytes[2],
        checksum_bytes[3],
    ]);
    if fnv1a32(body) != expected {
        return Err(DecodeError::BadChecksum);
    }
    let mut reader = Reader {
        bytes: body,
        pos: 4,
    };
    let op_count = reader.varint()?;
    // Sanity bound: each op needs at least 2 bytes.
    if op_count > (body.len() as u64) {
        return Err(DecodeError::Truncated);
    }
    let mut ops = Vec::with_capacity(op_count as usize);
    for _ in 0..op_count {
        match reader.byte()? {
            1 => {
                let id = reader.varint()?;
                let field_count = reader.varint()?;
                if field_count > body.len() as u64 {
                    return Err(DecodeError::Truncated);
                }
                let mut fields = Vec::with_capacity(field_count as usize);
                for _ in 0..field_count {
                    let field = reader.varint()?;
                    if field > u16::MAX as u64 {
                        return Err(DecodeError::BadTag);
                    }
                    fields.push((field as FieldId, reader.value()?));
                }
                ops.push(DeltaOp::Upsert { id, fields });
            }
            2 => ops.push(DeltaOp::Remove {
                id: reader.varint()?,
            }),
            _ => return Err(DecodeError::BadTag),
        }
    }
    if reader.pos != body.len() {
        return Err(DecodeError::TrailingBytes);
    }
    Ok(ops)
}
