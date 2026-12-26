//! Stream requests: the async work queue between the manager and
//! whatever actually loads data (disk, network, decompression).
//!
//! The manager plans and prioritises; the caller drains requests with
//! `poll_requests`, performs the load however it likes, and reports
//! back through `complete_request`. Completion events are queued for
//! polling — there are no threads or callbacks into user code here.

/// Lifecycle of one mip request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RequestState {
    Queued,
    InFlight,
    Completed,
    Failed,
    Cancelled,
}

/// One unit of streaming work: load mip `level` of `texture`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StreamRequest {
    pub texture: u64,
    pub level: u32,
    /// Bytes the caller will need to allocate / transfer.
    pub bytes: u64,
    /// Priority score; higher drains first. Derived from screen
    /// coverage and distance at enqueue time.
    pub priority: f32,
    pub state: RequestState,
}

/// A finished request, drained via `poll_completions`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompletionEvent {
    pub texture: u64,
    pub level: u32,
    pub bytes: u64,
    pub success: bool,
}

/// Priority score for a request. Screen coverage dominates (a texture
/// filling the screen matters most), distance breaks ties towards the
/// nearer surface, and coarser mips of the same texture go first so a
/// usable image appears before refinement.
pub fn priority_score(screen_coverage: Option<f32>, distance_m: f32, level: u32) -> f32 {
    let coverage = screen_coverage.unwrap_or(0.01).clamp(0.0, 1.0);
    let proximity = 1.0 / (1.0 + distance_m.max(0.0));
    coverage * 1000.0 + proximity * 10.0 + level as f32 * 0.01
}
