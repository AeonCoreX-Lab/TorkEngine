//! Save/load binary format for [`SessionState`], plus the shared
//! bounds-checked reader/writer the replication module reuses.
//!
//! Layout (all integers little-endian):
//! ```text
//! magic "TORKSESS" (8) | version u16 | tick u64
//! entity_count u32 | entities...
//! global_count u32 | globals... (name_len u16, name, len u32, bytes)
//! crc32 u32  (over every preceding byte)
//! entity: id u64 | position 3×f32 | rotation 4×f32 |
//!         velocity 3×f32 | health f32 | flags u32 |
//!         custom_len u32 | custom bytes
//! ```
//! Decoding validates magic, version and CRC before trusting any
//! count, and every read is bounds-checked with hard caps, so a
//! corrupt or hostile file is an error, never a panic or a huge
//! allocation. Version bumps must keep old files readable or
//! fail with [`SaveError::UnsupportedVersion`] — never guess.

use crate::crc::crc32;
use crate::state::{EntityState, SessionState};

pub const SAVE_MAGIC: &[u8; 8] = b"TORKSESS";
pub const SAVE_VERSION: u16 = 1;
/// Hard caps so a corrupt count cannot force a huge allocation.
pub const MAX_ENTITIES: u32 = 1_000_000;
pub const MAX_CUSTOM_BYTES: u32 = 16 * 1024 * 1024;
pub const MAX_GLOBALS: u32 = 65_536;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveError {
    BadMagic,
    UnsupportedVersion(u16),
    CrcMismatch { stored: u32, computed: u32 },
    Truncated,
    TooLarge(&'static str),
    InvalidUtf8,
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadMagic => write!(f, "not a TorkEngine session save (bad magic)"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported save version {v}"),
            Self::CrcMismatch { stored, computed } => write!(
                f,
                "save CRC mismatch (stored {stored:#010x}, computed {computed:#010x})"
            ),
            Self::Truncated => write!(f, "save data truncated"),
            Self::TooLarge(what) => write!(f, "save field too large: {what}"),
            Self::InvalidUtf8 => write!(f, "save contains invalid UTF-8"),
        }
    }
}
impl std::error::Error for SaveError {}

pub(crate) struct Writer(pub Vec<u8>);

impl Writer {
    pub fn new() -> Self {
        Self(Vec::new())
    }
    pub fn bytes(&mut self, data: &[u8]) {
        self.0.extend_from_slice(data);
    }
    pub fn u16(&mut self, v: u16) {
        self.bytes(&v.to_le_bytes());
    }
    pub fn u32(&mut self, v: u32) {
        self.bytes(&v.to_le_bytes());
    }
    pub fn u64(&mut self, v: u64) {
        self.bytes(&v.to_le_bytes());
    }
    pub fn f32(&mut self, v: f32) {
        self.bytes(&v.to_le_bytes());
    }
    pub fn entity(&mut self, e: &EntityState) {
        self.u64(e.id);
        for v in e.position {
            self.f32(v);
        }
        for v in e.rotation {
            self.f32(v);
        }
        for v in e.velocity {
            self.f32(v);
        }
        self.f32(e.health);
        self.u32(e.flags);
        self.u32(e.custom.len() as u32);
        self.bytes(&e.custom);
    }
    /// Append the CRC trailer and finish.
    pub fn finish_crc(mut self) -> Vec<u8> {
        let crc = crc32(&self.0);
        self.u32(crc);
        self.0
    }
}

pub(crate) struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    /// Verify and strip the CRC trailer, then read the body.
    pub fn with_crc(data: &'a [u8]) -> Result<Self, SaveError> {
        if data.len() < 4 {
            return Err(SaveError::Truncated);
        }
        let (body, trailer) = data.split_at(data.len() - 4);
        let stored = u32::from_le_bytes(trailer.try_into().expect("4 bytes"));
        let computed = crc32(body);
        if stored != computed {
            return Err(SaveError::CrcMismatch { stored, computed });
        }
        Ok(Self { data: body, pos: 0 })
    }

    pub fn take(&mut self, n: usize) -> Result<&'a [u8], SaveError> {
        let end = self.pos.checked_add(n).ok_or(SaveError::Truncated)?;
        let slice = self.data.get(self.pos..end).ok_or(SaveError::Truncated)?;
        self.pos = end;
        Ok(slice)
    }
    pub fn u16(&mut self) -> Result<u16, SaveError> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().expect("2 bytes")))
    }
    pub fn u32(&mut self) -> Result<u32, SaveError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().expect("4 bytes")))
    }
    pub fn u64(&mut self) -> Result<u64, SaveError> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().expect("8 bytes")))
    }
    pub fn f32(&mut self) -> Result<f32, SaveError> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into().expect("4 bytes")))
    }
    pub fn entity(&mut self) -> Result<EntityState, SaveError> {
        let id = self.u64()?;
        let mut position = [0.0; 3];
        for v in &mut position {
            *v = self.f32()?;
        }
        let mut rotation = [0.0; 4];
        for v in &mut rotation {
            *v = self.f32()?;
        }
        let mut velocity = [0.0; 3];
        for v in &mut velocity {
            *v = self.f32()?;
        }
        let health = self.f32()?;
        let flags = self.u32()?;
        let custom_len = self.u32()?;
        if custom_len > MAX_CUSTOM_BYTES {
            return Err(SaveError::TooLarge("entity custom blob"));
        }
        let custom = self.take(custom_len as usize)?.to_vec();
        Ok(EntityState {
            id,
            position,
            rotation,
            velocity,
            health,
            flags,
            custom,
        })
    }
    pub fn is_exhausted(&self) -> bool {
        self.pos == self.data.len()
    }
}

/// Serialise the full state (dirty flags are runtime bookkeeping
/// and are not saved; a loaded state starts clean).
pub fn encode_save(state: &SessionState) -> Vec<u8> {
    let mut w = Writer::new();
    w.bytes(SAVE_MAGIC);
    w.u16(SAVE_VERSION);
    w.u64(state.tick);
    w.u32(state.entities.len() as u32);
    for entity in state.entities.values() {
        w.entity(entity);
    }
    w.u32(state.globals.len() as u32);
    for (name, value) in &state.globals {
        w.u16(name.len() as u16);
        w.bytes(name.as_bytes());
        w.u32(value.len() as u32);
        w.bytes(value);
    }
    w.finish_crc()
}

pub fn decode_save(data: &[u8]) -> Result<SessionState, SaveError> {
    let mut r = Reader::with_crc(data)?;
    if r.take(8)? != SAVE_MAGIC {
        return Err(SaveError::BadMagic);
    }
    let version = r.u16()?;
    if version != SAVE_VERSION {
        return Err(SaveError::UnsupportedVersion(version));
    }
    let mut state = SessionState::new();
    state.tick = r.u64()?;
    let entity_count = r.u32()?;
    if entity_count > MAX_ENTITIES {
        return Err(SaveError::TooLarge("entity count"));
    }
    for _ in 0..entity_count {
        let entity = r.entity()?;
        state.entities.insert(entity.id, entity);
    }
    let global_count = r.u32()?;
    if global_count > MAX_GLOBALS {
        return Err(SaveError::TooLarge("global count"));
    }
    for _ in 0..global_count {
        let name_len = r.u16()? as usize;
        let name = std::str::from_utf8(r.take(name_len)?)
            .map_err(|_| SaveError::InvalidUtf8)?
            .to_owned();
        let value_len = r.u32()?;
        if value_len > MAX_CUSTOM_BYTES {
            return Err(SaveError::TooLarge("global blob"));
        }
        let value = r.take(value_len as usize)?.to_vec();
        state.globals.insert(name, value);
    }
    if !r.is_exhausted() {
        return Err(SaveError::TooLarge("trailing bytes"));
    }
    Ok(state)
}
