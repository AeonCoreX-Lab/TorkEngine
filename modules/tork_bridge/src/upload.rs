//! GPU buffer upload contract: dirty-range coalescing.
//!
//! Render-side buffers (the `tork_hiz` instance buffer is the
//! first consumer) are uploaded once and then patched: producers
//! report which fixed-size records changed, and this module turns
//! that set into the smallest practical list of byte ranges for
//! `buffer_update`-style partial uploads. Ranges separated by a
//! small gap merge — one slightly larger upload beats many tiny
//! ones — and when the dirty fraction crosses a threshold the
//! plan collapses to a single full upload, which is cheaper than
//! dozens of partials on every driver we target.
//!
//! The contract, shared by the Rust reference
//! (`tork_hiz::instance::upload_ranges`, instance units) and the
//! GDScript executor (`gpu/tork_instancing_rd.gd`):
//!
//! * record size is fixed for the buffer's lifetime;
//! * changed indices may arrive unsorted, duplicated, or past
//!   the end (ignored, never panicking mid-frame);
//! * output ranges are sorted, non-overlapping, record-aligned
//!   `(byte_offset, byte_len)` pairs inside the buffer;
//! * an empty change set produces an empty plan (no upload).

/// One partial-upload plan for a fixed-record buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadPlan {
    /// `(byte_offset, byte_len)` ranges, sorted, non-overlapping.
    pub ranges: Vec<(usize, usize)>,
    /// Total bytes the plan uploads (sum of range lengths).
    pub bytes: usize,
    /// True when the plan is a single whole-buffer upload.
    pub full: bool,
}

impl UploadPlan {
    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }
}

/// Coalesce changed record indices into an [`UploadPlan`].
///
/// * `record_bytes` — fixed record size (0 yields an empty plan).
/// * `record_count` — records in the buffer; indices past it are
///   ignored.
/// * `gap_records` — merge ranges separated by at most this many
///   unchanged records.
/// * `full_threshold` — dirty fraction in `(0, 1]` at or above
///   which the plan becomes one full upload. Values outside the
///   range disable the collapse (never / always handled by the
///   caller passing 0 changed records or all of them).
pub fn plan_upload(
    changed: &[u32],
    record_bytes: usize,
    record_count: u32,
    gap_records: u32,
    full_threshold: f32,
) -> UploadPlan {
    if record_bytes == 0 || record_count == 0 {
        return UploadPlan {
            ranges: Vec::new(),
            bytes: 0,
            full: false,
        };
    }
    let mut idx: Vec<u32> = changed
        .iter()
        .copied()
        .filter(|&i| i < record_count)
        .collect();
    idx.sort_unstable();
    idx.dedup();
    if idx.is_empty() {
        return UploadPlan {
            ranges: Vec::new(),
            bytes: 0,
            full: false,
        };
    }
    if full_threshold > 0.0
        && full_threshold <= 1.0
        && idx.len() as f32 >= full_threshold * record_count as f32
    {
        let bytes = record_count as usize * record_bytes;
        return UploadPlan {
            ranges: vec![(0, bytes)],
            bytes,
            full: true,
        };
    }
    let mut spans: Vec<(u32, u32)> = Vec::new(); // (first, end-exclusive)
    for i in idx {
        match spans.last_mut() {
            Some((_, end)) if i <= *end + gap_records => {
                *end = (*end).max(i + 1);
            }
            _ => spans.push((i, i + 1)),
        }
    }
    let ranges: Vec<(usize, usize)> = spans
        .into_iter()
        .map(|(first, end)| {
            (
                first as usize * record_bytes,
                (end - first) as usize * record_bytes,
            )
        })
        .collect();
    let bytes = ranges.iter().map(|(_, len)| len).sum();
    UploadPlan {
        ranges,
        bytes,
        full: false,
    }
}
