//! Resource declarations: what a pass may touch, and how long it lives.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResourceKind {
    Texture,
    Buffer,
}

/// Where a resource's storage comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lifetime {
    /// Created and destroyed inside one frame; eligible for aliasing.
    Transient,
    /// Kept across frames (temporal history, e.g. TAA/GI accumulation).
    /// Never culled away and never aliased.
    History,
    /// Owned outside the graph (swapchain image, imported texture).
    /// Always considered live; writes to it keep their pass alive.
    Imported,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceDesc {
    pub name: String,
    pub kind: ResourceKind,
    pub bytes: u64,
    pub lifetime: Lifetime,
}

impl ResourceDesc {
    pub fn transient_texture(name: &str, bytes: u64) -> Self {
        Self { name: name.into(), kind: ResourceKind::Texture, bytes, lifetime: Lifetime::Transient }
    }
    pub fn transient_buffer(name: &str, bytes: u64) -> Self {
        Self { name: name.into(), kind: ResourceKind::Buffer, bytes, lifetime: Lifetime::Transient }
    }
    pub fn history_texture(name: &str, bytes: u64) -> Self {
        Self { name: name.into(), kind: ResourceKind::Texture, bytes, lifetime: Lifetime::History }
    }
    pub fn imported_texture(name: &str, bytes: u64) -> Self {
        Self { name: name.into(), kind: ResourceKind::Texture, bytes, lifetime: Lifetime::Imported }
    }
}

/// How one pass uses one resource. The distinction drives dependency
/// edges and barrier generation: a pure `Write` may discard previous
/// contents, `ReadWrite` must preserve them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Access {
    Read,
    Write,
    ReadWrite,
}

impl Access {
    pub fn reads(self) -> bool {
        matches!(self, Access::Read | Access::ReadWrite)
    }
    pub fn writes(self) -> bool {
        matches!(self, Access::Write | Access::ReadWrite)
    }
}
