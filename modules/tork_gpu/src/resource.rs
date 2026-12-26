//! Resources that passes read and write, and their lifetimes.

/// Opaque handle to a resource declared in a [`crate::FrameGraph`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ResourceId(pub u32);

/// What kind of GPU allocation a resource is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResourceKind {
    Texture2D { width: u32, height: u32 },
    Buffer,
}

/// Declaration of one named GPU resource.
///
/// A resource is either *transient* (created for this frame graph,
/// eligible for lifetime aliasing with other transients) or
/// *imported* (produced outside the graph: Godot scene colour/depth,
/// persistent simulation state such as particle or foliage buffers).
/// Imported resources may be read before any pass writes them and
/// are never aliased.
#[derive(Debug, Clone, PartialEq)]
pub struct ResourceDesc {
    pub name: String,
    pub kind: ResourceKind,
    /// Allocation size in bytes; used for aliasing estimates.
    pub size_bytes: u64,
    pub imported: bool,
}

impl ResourceDesc {
    /// A transient 2D texture.
    pub fn texture(name: &str, width: u32, height: u32, bytes_per_pixel: u32) -> Self {
        Self {
            name: name.to_string(),
            kind: ResourceKind::Texture2D { width, height },
            size_bytes: width as u64 * height as u64 * bytes_per_pixel as u64,
            imported: false,
        }
    }

    /// A transient storage buffer.
    pub fn buffer(name: &str, size_bytes: u64) -> Self {
        Self {
            name: name.to_string(),
            kind: ResourceKind::Buffer,
            size_bytes,
            imported: false,
        }
    }

    /// Mark as imported/persistent (contents owned outside the graph).
    pub fn imported(mut self) -> Self {
        self.imported = true;
        self
    }

    pub fn is_transient(&self) -> bool {
        !self.imported
    }
}

/// How a pass accesses a resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Access {
    Read,
    Write,
    /// In-place update (simulation state): reads the previous
    /// contents and writes new ones in the same dispatch.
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

/// One resource use declared by a pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceUse {
    pub resource: ResourceId,
    pub access: Access,
}

/// First/last scheduled use of a resource, and its alias slot.
///
/// Indices are positions in the compiled schedule's pass order
/// (barrier steps do not count). Transient resources whose lifetime
/// intervals do not overlap may share an `alias_slot`, i.e. one
/// backing allocation reused across the frame. Imported resources
/// always have `alias_slot == None`. A declared-but-unused resource
/// has `first_use == last_use == None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceLifetime {
    pub resource: ResourceId,
    pub name: String,
    pub first_use: Option<usize>,
    pub last_use: Option<usize>,
    pub alias_slot: Option<u32>,
}

impl ResourceLifetime {
    /// Number of scheduled passes the resource is live across
    /// (0 when unused).
    pub fn span(&self) -> usize {
        match (self.first_use, self.last_use) {
            (Some(first), Some(last)) => last - first + 1,
            _ => 0,
        }
    }

    /// True when the two lifetime intervals overlap in the schedule.
    pub fn overlaps(&self, other: &ResourceLifetime) -> bool {
        match (
            self.first_use,
            self.last_use,
            other.first_use,
            other.last_use,
        ) {
            (Some(a0), Some(a1), Some(b0), Some(b1)) => a0 <= b1 && b0 <= a1,
            _ => false,
        }
    }
}
