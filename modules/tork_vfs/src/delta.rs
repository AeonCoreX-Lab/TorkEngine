//! Binary delta patcher: block-match diff between an old and a new
//! blob, producing Copy/Insert ops; applying the patch to the old
//! blob reproduces the new blob exactly (round-trip tested).
//!
//! Matching: every 16-byte window of the old blob is hashed into an
//! index; the new blob is scanned greedily, extending matches as
//! far as they go. Unmatched bytes become Insert ops.

use std::collections::HashMap;

const WINDOW: usize = 16;
const MAGIC: &[u8; 8] = b"TORKDLT1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Copy { offset: u64, len: u64 },
    Insert(Vec<u8>),
}

#[derive(Clone, Debug)]
pub struct Patch {
    pub old_len: u64,
    pub new_len: u64,
    pub ops: Vec<Op>,
}

fn window_hash(w: &[u8]) -> u64 {
    // FNV-1a over the window; collisions only cost a failed extend
    // check, never correctness (matches are byte-verified).
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &b in w {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

pub fn diff(old: &[u8], new: &[u8]) -> Patch {
    let mut index: HashMap<u64, Vec<usize>> = HashMap::new();
    if old.len() >= WINDOW {
        for i in 0..=old.len() - WINDOW {
            index.entry(window_hash(&old[i..i + WINDOW])).or_default().push(i);
        }
    }
    let mut ops: Vec<Op> = Vec::new();
    let mut pending_insert: Vec<u8> = Vec::new();
    let mut pos = 0usize;
    while pos < new.len() {
        let mut best: Option<(usize, usize)> = None; // (old offset, len)
        if pos + WINDOW <= new.len() {
            if let Some(candidates) = index.get(&window_hash(&new[pos..pos + WINDOW])) {
                for &cand in candidates.iter().take(64) {
                    if old[cand..cand + WINDOW] != new[pos..pos + WINDOW] {
                        continue;
                    }
                    let mut len = WINDOW;
                    while pos + len < new.len()
                        && cand + len < old.len()
                        && old[cand + len] == new[pos + len]
                    {
                        len += 1;
                    }
                    if best.map(|(_, bl)| len > bl).unwrap_or(true) {
                        best = Some((cand, len));
                    }
                }
            }
        }
        match best {
            Some((offset, len)) if len >= WINDOW => {
                if !pending_insert.is_empty() {
                    ops.push(Op::Insert(std::mem::take(&mut pending_insert)));
                }
                // Merge with a contiguous previous copy.
                if let Some(Op::Copy { offset: po, len: pl }) = ops.last_mut() {
                    if *po + *pl == offset as u64 {
                        *pl += len as u64;
                        pos += len;
                        continue;
                    }
                }
                ops.push(Op::Copy { offset: offset as u64, len: len as u64 });
                pos += len;
            }
            _ => {
                pending_insert.push(new[pos]);
                pos += 1;
            }
        }
    }
    if !pending_insert.is_empty() {
        ops.push(Op::Insert(pending_insert));
    }
    Patch { old_len: old.len() as u64, new_len: new.len() as u64, ops }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeltaError {
    BadMagic,
    Truncated,
    OldLengthMismatch,
    CopyOutOfBounds,
    NewLengthMismatch,
}

impl std::fmt::Display for DeltaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for DeltaError {}

pub fn apply(old: &[u8], patch: &Patch) -> Result<Vec<u8>, DeltaError> {
    if old.len() as u64 != patch.old_len {
        return Err(DeltaError::OldLengthMismatch);
    }
    let mut out = Vec::with_capacity(patch.new_len as usize);
    for op in &patch.ops {
        match op {
            Op::Copy { offset, len } => {
                let (o, l) = (*offset as usize, *len as usize);
                if o + l > old.len() {
                    return Err(DeltaError::CopyOutOfBounds);
                }
                out.extend_from_slice(&old[o..o + l]);
            }
            Op::Insert(bytes) => out.extend_from_slice(bytes),
        }
    }
    if out.len() as u64 != patch.new_len {
        return Err(DeltaError::NewLengthMismatch);
    }
    Ok(out)
}

/// Serialise: magic | u64 old_len | u64 new_len | u32 op_count |
/// per op: u8 kind (0 copy: u64 offset, u64 len; 1 insert: u64 len, bytes)
pub fn encode(patch: &Patch) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&patch.old_len.to_le_bytes());
    out.extend_from_slice(&patch.new_len.to_le_bytes());
    out.extend_from_slice(&(patch.ops.len() as u32).to_le_bytes());
    for op in &patch.ops {
        match op {
            Op::Copy { offset, len } => {
                out.push(0);
                out.extend_from_slice(&offset.to_le_bytes());
                out.extend_from_slice(&len.to_le_bytes());
            }
            Op::Insert(bytes) => {
                out.push(1);
                out.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
                out.extend_from_slice(bytes);
            }
        }
    }
    out
}

pub fn decode(bytes: &[u8]) -> Result<Patch, DeltaError> {
    if bytes.len() < 28 || &bytes[..8] != MAGIC {
        return Err(DeltaError::BadMagic);
    }
    let mut pos = 8usize;
    let read_u64 = |pos: &mut usize| -> Result<u64, DeltaError> {
        if *pos + 8 > bytes.len() {
            return Err(DeltaError::Truncated);
        }
        let v = u64::from_le_bytes(bytes[*pos..*pos + 8].try_into().unwrap());
        *pos += 8;
        Ok(v)
    };
    let old_len = read_u64(&mut pos)?;
    let new_len = read_u64(&mut pos)?;
    if pos + 4 > bytes.len() {
        return Err(DeltaError::Truncated);
    }
    let op_count = u32::from_le_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
    pos += 4;
    let mut ops = Vec::with_capacity(op_count);
    for _ in 0..op_count {
        if pos >= bytes.len() {
            return Err(DeltaError::Truncated);
        }
        let kind = bytes[pos];
        pos += 1;
        match kind {
            0 => {
                let offset = read_u64(&mut pos)?;
                let len = read_u64(&mut pos)?;
                ops.push(Op::Copy { offset, len });
            }
            1 => {
                let len = read_u64(&mut pos)? as usize;
                if pos + len > bytes.len() {
                    return Err(DeltaError::Truncated);
                }
                ops.push(Op::Insert(bytes[pos..pos + len].to_vec()));
                pos += len;
            }
            _ => return Err(DeltaError::BadMagic),
        }
    }
    Ok(Patch { old_len, new_len, ops })
}
