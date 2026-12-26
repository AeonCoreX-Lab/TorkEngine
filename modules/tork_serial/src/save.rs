//! Public save/replication API over the FlatBuffers wire format.
//!
//! Encoding produces one self-contained buffer (file identifier
//! `TKSV`). Decoding verifies the whole buffer once, then hands out
//! zero-copy views: entity names borrow directly from the input
//! bytes, scalar/struct fields are read in place. Nothing is
//! allocated on the read path unless `to_owned` is called.

use flatbuffers::FlatBufferBuilder;

use crate::entity::{EntityState, Quat, SaveData, Vec3};
use crate::error::{Error, Result};
use crate::flat::{self, EntityTable, SaveTable};

/// Reusable encoder for the replication hot path: keeps the builder
/// buffer alive between snapshots instead of reallocating per tick.
pub struct Encoder {
    fbb: FlatBufferBuilder<'static>,
}

impl Default for Encoder {
    fn default() -> Self {
        Self::new()
    }
}

impl Encoder {
    pub fn new() -> Self {
        Encoder { fbb: FlatBufferBuilder::with_capacity(4096) }
    }

    /// Encode one snapshot. The returned bytes borrow the encoder;
    /// copy them out (or send them) before the next `encode` call.
    pub fn encode(&mut self, save: &SaveData) -> &[u8] {
        self.fbb.reset();
        flat::build_save(&mut self.fbb, save)
    }
}

/// One-shot encode to an owned buffer (save files, tests).
pub fn encode_save(save: &SaveData) -> Vec<u8> {
    Encoder::new().encode(save).to_vec()
}

/// Zero-copy view of one entity inside a verified save buffer.
#[derive(Copy, Clone)]
pub struct EntityView<'a>(EntityTable<'a>);

impl<'a> EntityView<'a> {
    pub fn id(&self) -> u64 {
        self.0.id()
    }
    pub fn position(&self) -> Vec3 {
        self.0.position()
    }
    pub fn rotation(&self) -> Quat {
        self.0.rotation()
    }
    pub fn health(&self) -> f32 {
        self.0.health()
    }
    /// Borrowed from the input buffer — no copy, no allocation.
    pub fn name(&self) -> &'a str {
        self.0.name()
    }
    pub fn to_owned(&self) -> EntityState {
        EntityState {
            id: self.id(),
            position: self.position(),
            rotation: self.rotation(),
            health: self.health(),
            name: self.name().to_string(),
        }
    }
}

/// Zero-copy view of a verified save/replication buffer.
pub struct SaveView<'a> {
    table: SaveTable<'a>,
}

impl<'a> SaveView<'a> {
    /// Verify `bytes` (identifier, structure, string UTF-8, version)
    /// and return a view borrowing them. Safe on untrusted input:
    /// malformed buffers return `Err`, never panic or read OOB.
    pub fn parse(bytes: &'a [u8]) -> Result<SaveView<'a>> {
        // Identifier sits after the 4-byte root offset.
        if bytes.len() < 8 || &bytes[4..8] != flat::FILE_IDENTIFIER.as_bytes() {
            return Err(Error::BadIdentifier);
        }
        let table = flatbuffers::root::<SaveTable>(bytes)?;
        if table.version() > crate::CURRENT_VERSION {
            return Err(Error::UnsupportedVersion(table.version()));
        }
        Ok(SaveView { table })
    }

    /// Parse without verification, for buffers from a trusted source
    /// (own server, own save after container CRC check). Much faster
    /// than [`SaveView::parse`]; the identifier and version are still
    /// checked.
    ///
    /// # Safety
    /// `bytes` must be a well-formed buffer produced by this crate's
    /// encoder. Malformed input may panic or read out of bounds.
    pub unsafe fn parse_unchecked(bytes: &'a [u8]) -> Result<SaveView<'a>> {
        if bytes.len() < 8 || &bytes[4..8] != flat::FILE_IDENTIFIER.as_bytes() {
            return Err(Error::BadIdentifier);
        }
        let table = flatbuffers::root_unchecked::<SaveTable>(bytes);
        if table.version() > crate::CURRENT_VERSION {
            return Err(Error::UnsupportedVersion(table.version()));
        }
        Ok(SaveView { table })
    }

    pub fn version(&self) -> u32 {
        self.table.version()
    }
    pub fn tick(&self) -> u64 {
        self.table.tick()
    }
    pub fn entity_count(&self) -> usize {
        self.table.entities().len()
    }
    pub fn entity(&self, index: usize) -> Option<EntityView<'a>> {
        let entities = self.table.entities();
        if index < entities.len() {
            Some(EntityView(entities.get(index)))
        } else {
            None
        }
    }
    pub fn entities(&self) -> impl Iterator<Item = EntityView<'a>> + 'a {
        let entities = self.table.entities();
        (0..entities.len()).map(move |i| EntityView(entities.get(i)))
    }
    /// Materialise the whole snapshot (allocates; read path only
    /// when the caller actually needs owned state).
    pub fn to_owned(&self) -> SaveData {
        SaveData {
            version: self.version(),
            tick: self.tick(),
            entities: self.entities().map(|e| e.to_owned()).collect(),
        }
    }
}
