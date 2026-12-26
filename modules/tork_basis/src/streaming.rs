//! Mip-streaming hints and fetch planning.
//!
//! KTX2 stores levels smallest-first precisely so a loader can
//! stream: show the 1x1..64x64 tail immediately, fetch larger levels
//! as the camera approaches. This module owns:
//! - the hint metadata cooked into KVD (`TorkMipStreaming` key), and
//! - the runtime planner that turns a byte budget / desired level
//!   into an ordered fetch list against a parsed file.
//!
//! Hints are advisory: a loader that ignores them still gets a
//! correct texture, just without the streaming policy.

use crate::error::{BasisError, Result};
use crate::ktx2::Ktx2File;
use crate::kvd::{self, KeyValue};

/// KVD key carrying the encoded [`StreamingHints`].
pub const HINTS_KEY: &str = "TorkMipStreaming";
const HINTS_VERSION: u8 = 1;

/// Cook-time streaming policy for one texture/group.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct StreamingHints {
    /// Smallest levels kept permanently resident (the always-loaded
    /// tail), counted from the smallest level up.
    pub resident_tail_levels: u32,
    /// Fetch priority 0 (background) ..= 255 (hero texture).
    pub priority: u8,
    /// Screen-space texel density target x100 (100 = 1 texel/pixel);
    /// the planner stops fetching once this density is reached.
    pub texel_density_x100: u16,
    /// Allow evicting large levels under memory pressure.
    pub evictable: bool,
}

impl Default for StreamingHints {
    fn default() -> Self {
        StreamingHints {
            resident_tail_levels: 4,
            priority: 128,
            texel_density_x100: 100,
            evictable: true,
        }
    }
}

impl StreamingHints {
    /// Encode as KVD value bytes: version, tail, priority, density
    /// (u16 LE), flags. Fixed 6-byte layout, versioned for growth.
    pub fn encode(&self) -> Vec<u8> {
        let mut v = vec![
            HINTS_VERSION,
            self.resident_tail_levels.min(255) as u8,
            self.priority,
        ];
        v.extend_from_slice(&self.texel_density_x100.to_le_bytes());
        v.push(if self.evictable { 1 } else { 0 });
        v
    }
    pub fn decode(bytes: &[u8]) -> Result<StreamingHints> {
        if bytes.len() != 6 || bytes[0] != HINTS_VERSION {
            return Err(BasisError::InvalidKvd("unknown TorkMipStreaming hint layout"));
        }
        Ok(StreamingHints {
            resident_tail_levels: bytes[1] as u32,
            priority: bytes[2],
            texel_density_x100: u16::from_le_bytes([bytes[3], bytes[4]]),
            evictable: bytes[5] & 1 != 0,
        })
    }
    /// Write these hints into a KVD entry list (insert or replace).
    pub fn write_into(&self, entries: &mut Vec<KeyValue>) -> Result<()> {
        kvd::set(entries, HINTS_KEY, self.encode())
    }
    /// Read hints from a parsed file, if the cooker wrote them.
    pub fn read_from(file: &Ktx2File) -> Option<StreamingHints> {
        kvd::get(&file.key_values, HINTS_KEY)
            .and_then(|kv| StreamingHints::decode(&kv.value).ok())
    }
}

/// One level fetch in a streaming plan.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LevelFetch {
    /// Mip level index, 0 = largest.
    pub level: u32,
    /// Byte range of the stored level inside the KTX2 file, so a
    /// range-request / mmap loader fetches exactly these bytes.
    pub file_offset: u64,
    pub stored_bytes: u64,
}

/// Ordered fetch plan: smallest level first (immediately displayable,
/// matches on-disk order), growing toward the desired level.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct StreamPlan {
    pub fetches: Vec<LevelFetch>,
    /// Largest level the plan reaches (0 = full resolution).
    pub finest_level: u32,
    /// Stored bytes the plan downloads in total.
    pub total_stored_bytes: u64,
    /// Bytes of the always-resident tail within this plan.
    pub resident_bytes: u64,
}

/// Plan streaming `file` down to `desired_finest_level` (0 = base)
/// within `byte_budget` stored bytes. The resident tail is always
/// included first; larger levels are added while the budget holds.
/// A budget too small for even the tail still returns the single
/// smallest level — something displayable beats nothing.
pub fn plan_stream(
    file: &Ktx2File,
    hints: &StreamingHints,
    desired_finest_level: u32,
    byte_budget: u64,
) -> StreamPlan {
    let levels = file.header.stored_levels();
    let finest = desired_finest_level.min(levels - 1);
    // Candidate levels, smallest first, down to the desired finest.
    let candidates: Vec<u32> = (finest..levels).rev().collect();
    let tail_count = (hints.resident_tail_levels as usize).min(candidates.len());
    let mut fetches = Vec::new();
    let mut total = 0u64;
    let mut resident = 0u64;
    for (i, &level) in candidates.iter().enumerate() {
        let idx = &file.level_index[level as usize];
        let in_tail = i < tail_count;
        if !in_tail && total + idx.byte_length > byte_budget && !fetches.is_empty() {
            break;
        }
        total += idx.byte_length;
        if in_tail {
            resident += idx.byte_length;
        }
        fetches.push(LevelFetch {
            level,
            file_offset: idx.byte_offset,
            stored_bytes: idx.byte_length,
        });
    }
    let finest_level = fetches.last().map(|f| f.level).unwrap_or(levels - 1);
    StreamPlan { fetches, finest_level, total_stored_bytes: total, resident_bytes: resident }
}

/// Finest level worth fetching for an on-screen size: the level
/// whose dimensions first drop to/below `screen_px` texels across,
/// scaled by the hint density. Pure planning math for LOD selection.
pub fn desired_level_for_screen(
    base_width: u32,
    screen_px: u32,
    hints: &StreamingHints,
    stored_levels: u32,
) -> u32 {
    if base_width == 0 || stored_levels == 0 {
        return 0;
    }
    // Texels wanted across: screen pixels * density.
    let wanted = (screen_px as u64 * hints.texel_density_x100.max(1) as u64) / 100;
    let mut level = 0u32;
    while level + 1 < stored_levels && (base_width as u64 >> (level + 1)) >= wanted.max(1) {
        level += 1;
    }
    level
}
