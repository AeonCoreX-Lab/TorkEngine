//! Pass descriptors: one dispatch (or draw) in the frame graph.

use crate::resource::{Access, ResourceId, ResourceUse};

/// What kind of work a pass submits on Godot's RenderingDevice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PassKind {
    Compute,
    /// Rasterisation pass (extent is in pixels).
    Graphics,
    /// Buffer/texture copy or blit.
    Copy,
}

/// PSO prewarm priority, mirroring `tork_pso::Priority` so a
/// [`crate::PrewarmPlan`] can be fed straight into that crate's
/// `PrewarmQueue` without this crate depending on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PrewarmPriority {
    Low = 0,
    Normal = 1,
    High = 2,
    Critical = 3,
}

/// Ceiling division for dispatch sizing: how many workgroups of
/// `workgroup` threads cover `extent` elements. `extent == 0`
/// yields 0 groups; callers validate emptiness separately.
pub fn ceil_div(extent: u32, workgroup: u32) -> u32 {
    if workgroup == 0 {
        return 0;
    }
    extent / workgroup + u32::from(extent % workgroup != 0)
}

/// Workgroup counts for a 3D extent, per axis ceiling division.
/// This is exactly the `groups_x/groups_y/groups_z` triple handed to
/// `RenderingDevice.compute_list_dispatch`.
pub fn dispatch_groups(extent: [u32; 3], workgroup: [u32; 3]) -> [u32; 3] {
    [
        ceil_div(extent[0], workgroup[0]),
        ceil_div(extent[1], workgroup[1]),
        ceil_div(extent[2], workgroup[2]),
    ]
}

/// Descriptor of one pass. Build with [`PassDesc::new`] and the
/// chainable setters; resource uses are declared explicitly so the
/// graph can derive dependencies, barriers and lifetimes.
#[derive(Debug, Clone, PartialEq)]
pub struct PassDesc {
    pub name: String,
    /// Engine module this pass mirrors (e.g. `"tork_hiz"`), for
    /// diagnostics and the standard frame preset. `""` if none.
    pub source_module: &'static str,
    pub kind: PassKind,
    /// Shader identifier (path or registered name) the harness
    /// compiles; also the PSO prewarm key material.
    pub shader: String,
    /// Threads per workgroup (compute) or tile size (graphics/copy).
    pub workgroup: [u32; 3],
    /// Elements to cover: pixels for image passes, items for buffers.
    pub extent: [u32; 3],
    pub uses: Vec<ResourceUse>,
    /// Explicit ordering dependencies on other pass names, beyond
    /// the resource hazards the graph derives automatically.
    pub depends_on: Vec<String>,
    pub prewarm_priority: PrewarmPriority,
    /// Estimated pipeline compile cost for the prewarm budget.
    pub estimated_compile_ms: f32,
}

impl PassDesc {
    pub fn new(name: &str, shader: &str) -> Self {
        Self {
            name: name.to_string(),
            source_module: "",
            kind: PassKind::Compute,
            shader: shader.to_string(),
            workgroup: [8, 8, 1],
            extent: [1, 1, 1],
            uses: Vec::new(),
            depends_on: Vec::new(),
            prewarm_priority: PrewarmPriority::Normal,
            estimated_compile_ms: 1.0,
        }
    }

    pub fn module(mut self, source_module: &'static str) -> Self {
        self.source_module = source_module;
        self
    }

    pub fn kind(mut self, kind: PassKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn workgroup(mut self, workgroup: [u32; 3]) -> Self {
        self.workgroup = workgroup;
        self
    }

    /// 2D extent (z = 1), the common image-pass case.
    pub fn extent2d(mut self, width: u32, height: u32) -> Self {
        self.extent = [width, height, 1];
        self
    }

    /// 1D extent (y = z = 1), the common buffer-pass case.
    pub fn extent1d(mut self, items: u32) -> Self {
        self.extent = [items, 1, 1];
        self
    }

    pub fn extent(mut self, extent: [u32; 3]) -> Self {
        self.extent = extent;
        self
    }

    fn use_resource(mut self, resource: ResourceId, access: Access) -> Self {
        self.uses.push(ResourceUse { resource, access });
        self
    }

    pub fn read(self, resource: ResourceId) -> Self {
        self.use_resource(resource, Access::Read)
    }

    pub fn write(self, resource: ResourceId) -> Self {
        self.use_resource(resource, Access::Write)
    }

    pub fn read_write(self, resource: ResourceId) -> Self {
        self.use_resource(resource, Access::ReadWrite)
    }

    pub fn depends_on(mut self, pass_name: &str) -> Self {
        self.depends_on.push(pass_name.to_string());
        self
    }

    pub fn priority(mut self, priority: PrewarmPriority) -> Self {
        self.prewarm_priority = priority;
        self
    }

    pub fn compile_estimate_ms(mut self, ms: f32) -> Self {
        self.estimated_compile_ms = ms.max(0.0);
        self
    }

    /// Workgroup counts this pass dispatches with.
    pub fn groups(&self) -> [u32; 3] {
        dispatch_groups(self.extent, self.workgroup)
    }

    /// Total threads launched (groups x workgroup size), including
    /// the overhang threads shaders must bounds-check away.
    pub fn threads_launched(&self) -> u64 {
        let g = self.groups();
        g.iter().zip(self.workgroup.iter()).fold(1u64, |acc, (g, w)| {
            acc * (*g as u64) * (*w as u64)
        })
    }
}
