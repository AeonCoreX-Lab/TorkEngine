//! Plain owned entity state — the types game code works with.
//! The wire formats (FlatBuffers shipped, Cap'n Proto evaluation)
//! encode/decode these; zero-copy views borrow from the buffer.

/// 3D position. Also the FlatBuffers `struct Vec3` wire layout
/// (three little-endian f32, 12 bytes, alignment 4).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[repr(C)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
    pub fn new(x: f32, y: f32, z: f32) -> Self {
        Vec3 { x, y, z }
    }
}

/// Rotation quaternion. Also the FlatBuffers `struct Quat` wire
/// layout (four little-endian f32, 16 bytes, alignment 4).
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(C)]
pub struct Quat {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

impl Quat {
    pub const IDENTITY: Quat = Quat { x: 0.0, y: 0.0, z: 0.0, w: 1.0 };
    pub fn new(x: f32, y: f32, z: f32, w: f32) -> Self {
        Quat { x, y, z, w }
    }
}

impl Default for Quat {
    fn default() -> Self {
        Quat::IDENTITY
    }
}

/// Health value elided from the wire when equal (schema default).
pub const DEFAULT_HEALTH: f32 = 100.0;

/// One entity's replicated/saved state.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityState {
    pub id: u64,
    pub position: Vec3,
    pub rotation: Quat,
    pub health: f32,
    pub name: String,
}

impl EntityState {
    pub fn new(id: u64, name: impl Into<String>) -> Self {
        EntityState {
            id,
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            health: DEFAULT_HEALTH,
            name: name.into(),
        }
    }
}

/// A whole save / replication snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct SaveData {
    /// Schema version written to the wire. `SaveView::parse` rejects
    /// versions newer than [`crate::CURRENT_VERSION`].
    pub version: u32,
    /// Simulation tick the snapshot was taken at.
    pub tick: u64,
    pub entities: Vec<EntityState>,
}

impl SaveData {
    pub fn new(tick: u64, entities: Vec<EntityState>) -> Self {
        SaveData { version: crate::CURRENT_VERSION, tick, entities }
    }
}
