//! Pass declarations: one unit of GPU work plus its resource accesses.

use crate::resource::Access;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PassKind {
    Raster,
    Compute,
    Transfer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassDesc {
    pub name: String,
    pub kind: PassKind,
    /// (resource name, access) pairs, in declaration order.
    pub accesses: Vec<(String, Access)>,
    /// Tie-breaker when several passes are ready: lower runs earlier.
    pub priority: i32,
    pub enabled: bool,
    /// Pass has effects outside the graph (present, readback, debug
    /// draw); culling must keep it even if nothing reads its outputs.
    pub side_effect: bool,
}

impl PassDesc {
    pub fn new(name: &str, kind: PassKind) -> Self {
        Self {
            name: name.into(),
            kind,
            accesses: Vec::new(),
            priority: 0,
            enabled: true,
            side_effect: false,
        }
    }
    pub fn read(mut self, resource: &str) -> Self {
        self.accesses.push((resource.into(), Access::Read));
        self
    }
    pub fn write(mut self, resource: &str) -> Self {
        self.accesses.push((resource.into(), Access::Write));
        self
    }
    pub fn read_write(mut self, resource: &str) -> Self {
        self.accesses.push((resource.into(), Access::ReadWrite));
        self
    }
    pub fn priority(mut self, priority: i32) -> Self {
        self.priority = priority;
        self
    }
    pub fn side_effect(mut self) -> Self {
        self.side_effect = true;
        self
    }
    pub fn disabled(mut self) -> Self {
        self.enabled = false;
        self
    }
}
