//! KTX2 key/value data (KVD).
//!
//! Each entry: `keyAndValueByteLength u32`, then `key` bytes, a NUL,
//! then the raw `value` bytes, then zero padding so the whole entry
//! (length field included) is a multiple of 4 bytes. Standard keys
//! include `KTXwriter`, `KTXorientation` and `KTXswizzle`; TorkEngine
//! adds its own `Tork*` keys for mip-streaming hints (see
//! [`crate::streaming`]).

use crate::error::{put_u32, u32le, BasisError, Result};

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct KeyValue {
    pub key: String,
    pub value: Vec<u8>,
}

impl KeyValue {
    pub fn new(key: &str, value: impl Into<Vec<u8>>) -> Result<KeyValue> {
        if key.is_empty() || key.contains('\0') {
            return Err(BasisError::InvalidKvd("key must be non-empty, no NUL"));
        }
        Ok(KeyValue { key: key.to_string(), value: value.into() })
    }
    /// Value interpreted as UTF-8 text, if it is.
    pub fn value_str(&self) -> Option<&str> {
        std::str::from_utf8(&self.value).ok()
    }
}

/// Parse a whole KVD section; it must be consumed exactly.
pub fn parse_kvd(section: &[u8]) -> Result<Vec<KeyValue>> {
    let mut out = Vec::new();
    let mut at = 0usize;
    while at < section.len() {
        if section.len() - at < 4 {
            return Err(BasisError::InvalidKvd("trailing bytes after last entry"));
        }
        let len = u32le(section, at) as usize;
        at += 4;
        if len == 0 || at + len > section.len() {
            return Err(BasisError::InvalidKvd("entry length overruns section"));
        }
        let entry = &section[at..at + len];
        let nul = entry
            .iter()
            .position(|&b| b == 0)
            .ok_or(BasisError::InvalidKvd("key is not NUL-terminated"))?;
        if nul == 0 {
            return Err(BasisError::InvalidKvd("empty key"));
        }
        let key = std::str::from_utf8(&entry[..nul])
            .map_err(|_| BasisError::InvalidKvd("key is not UTF-8"))?
            .to_string();
        out.push(KeyValue { key, value: entry[nul + 1..].to_vec() });
        at += len;
        // valuePadding: zeros up to the next multiple of 4.
        let pad = (4 - (len % 4)) % 4;
        if at + pad > section.len() {
            return Err(BasisError::InvalidKvd("value padding overruns section"));
        }
        if section[at..at + pad].iter().any(|&b| b != 0) {
            return Err(BasisError::InvalidKvd("value padding must be zero"));
        }
        at += pad;
    }
    Ok(out)
}

/// Serialise entries into a KVD section (empty input = empty section).
pub fn write_kvd(entries: &[KeyValue]) -> Vec<u8> {
    let mut out = Vec::new();
    for e in entries {
        let len = e.key.len() + 1 + e.value.len();
        put_u32(&mut out, len as u32);
        out.extend_from_slice(e.key.as_bytes());
        out.push(0);
        out.extend_from_slice(&e.value);
        let pad = (4 - (len % 4)) % 4;
        out.resize(out.len() + pad, 0);
    }
    out
}

/// Look up a key (first match wins, as writers must not duplicate).
pub fn get<'a>(entries: &'a [KeyValue], key: &str) -> Option<&'a KeyValue> {
    entries.iter().find(|e| e.key == key)
}

/// Insert or replace a key, keeping entry order stable.
pub fn set(entries: &mut Vec<KeyValue>, key: &str, value: Vec<u8>) -> Result<()> {
    let kv = KeyValue::new(key, value)?;
    if let Some(slot) = entries.iter_mut().find(|e| e.key == key) {
        *slot = kv;
    } else {
        entries.push(kv);
    }
    Ok(())
}
