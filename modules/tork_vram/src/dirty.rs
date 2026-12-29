//! Coalesced dirty byte ranges.
//!
//! Ranges are kept sorted, disjoint and separated by more than
//! the merge gap, so the range list *is* the upload copy list:
//! planning never re-sorts or re-merges. Insertion is a binary
//! search plus a local merge.

/// Half-open byte range `[start, end)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ByteRange {
    pub start: usize,
    pub end: usize,
}

impl ByteRange {
    pub fn new(start: usize, end: usize) -> Self {
        ByteRange { start, end }
    }
    pub fn len(&self) -> usize {
        self.end.saturating_sub(self.start)
    }
    pub fn is_empty(&self) -> bool {
        self.end <= self.start
    }
}

#[derive(Clone, Debug)]
pub struct DirtyRanges {
    ranges: Vec<ByteRange>,
    merge_gap: usize,
}

impl DirtyRanges {
    pub fn new(merge_gap: usize) -> Self {
        DirtyRanges {
            ranges: Vec::new(),
            merge_gap,
        }
    }

    pub fn ranges(&self) -> &[ByteRange] {
        &self.ranges
    }

    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }

    pub fn total_bytes(&self) -> usize {
        self.ranges.iter().map(|r| r.len()).sum()
    }

    pub fn clear(&mut self) {
        self.ranges.clear();
    }

    /// Mark `[start, end)` dirty, coalescing with neighbours
    /// that overlap, touch, or lie within the merge gap.
    pub fn insert(&mut self, start: usize, end: usize) {
        if end <= start {
            return;
        }
        // Fast path: inserts at or after the last range (the
        // common case — ECS sync visits slots in near-sequential
        // order) merge with the tail or append, O(1) amortised
        // instead of splicing the whole list per element.
        if let Some(last) = self.ranges.last_mut() {
            if start >= last.start {
                if start <= last.end.saturating_add(self.merge_gap) {
                    last.end = last.end.max(end);
                } else {
                    self.ranges.push(ByteRange::new(start, end));
                }
                return;
            }
        }
        // First range that could merge: its end + gap >= start.
        let first = self
            .ranges
            .partition_point(|r| r.end.saturating_add(self.merge_gap) < start);
        let mut merged = ByteRange::new(start, end);
        let mut last = first;
        while last < self.ranges.len()
            && self.ranges[last].start <= merged.end.saturating_add(self.merge_gap)
        {
            merged.start = merged.start.min(self.ranges[last].start);
            merged.end = merged.end.max(self.ranges[last].end);
            last += 1;
        }
        self.ranges.splice(first..last, [merged]);
    }

    pub fn insert_element(&mut self, index: usize, stride: usize) {
        self.insert(index * stride, (index + 1) * stride);
    }

    /// Mark everything below `end` dirty (full upload).
    pub fn insert_full(&mut self, end: usize) {
        self.insert(0, end);
    }

    /// Drop dirty bytes at or above `limit` (buffer shrank; those
    /// bytes are no longer live and must not upload).
    pub fn clip(&mut self, limit: usize) {
        self.ranges.retain(|r| r.start < limit);
        if let Some(last) = self.ranges.last_mut() {
            last.end = last.end.min(limit);
        }
    }

    /// Remove exactly the given ranges (an upload plan that was
    /// committed). Ranges may split a dirty range in two when a
    /// budget cut through it.
    pub fn subtract(&mut self, removed: &[ByteRange]) {
        if removed.is_empty() || self.ranges.is_empty() {
            return;
        }
        // Both lists are sorted and disjoint: two-pointer sweep,
        // O(ranges + removed). `removed` must be sorted (upload
        // plan copies always are).
        let mut out: Vec<ByteRange> = Vec::with_capacity(self.ranges.len());
        let mut cut_idx = 0;
        for range in self.ranges.drain(..) {
            let mut start = range.start;
            while cut_idx < removed.len() && removed[cut_idx].end <= start {
                cut_idx += 1;
            }
            let mut i = cut_idx;
            while i < removed.len() && removed[i].start < range.end {
                let cut = removed[i];
                if cut.start > start {
                    out.push(ByteRange::new(start, cut.start.min(range.end)));
                }
                start = start.max(cut.end);
                if start >= range.end {
                    break;
                }
                i += 1;
            }
            if start < range.end {
                out.push(ByteRange::new(start, range.end));
            }
        }
        self.ranges = out;
    }
}
