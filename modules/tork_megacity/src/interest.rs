//! Interest management: area-of-interest filtering plus
//! bandwidth-budget update-rate allocation.

#[derive(Clone, Copy, Debug)]
pub struct InterestEntity {
    pub id: u32,
    pub pos: [f32; 2],
    /// Gameplay importance multiplier (players/vehicles > props).
    pub importance: f32,
    /// Bytes one update of this entity costs on the wire.
    pub bytes_per_update: u32,
    /// Fastest update rate this entity ever needs, Hz.
    pub max_rate_hz: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Allocation {
    pub id: u32,
    pub rate_hz: f32,
    pub bytes_per_s: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct InterestManager {
    /// Entities farther than this from the observer are not
    /// replicated at all, metres.
    pub aoi_radius_m: f32,
    /// Total replication budget for this observer, bytes/second.
    pub bandwidth_bytes_per_s: u32,
}

impl InterestManager {
    /// Allocate update rates for one observer. Entities outside
    /// the AOI are dropped. The rest are scored by
    /// importance / (1 + distance/50) per byte and funded greedily
    /// in that order up to their max rate, until the budget is
    /// spent; an entity may receive a partial rate, and entities
    /// that get nothing are omitted. Total allocated bytes never
    /// exceed the budget.
    pub fn allocate(
        &self,
        observer_pos: [f32; 2],
        entities: &[InterestEntity],
    ) -> Vec<Allocation> {
        let mut scored: Vec<(f32, &InterestEntity)> = Vec::new();
        for e in entities {
            let dx = e.pos[0] - observer_pos[0];
            let dz = e.pos[1] - observer_pos[1];
            let dist = (dx * dx + dz * dz).sqrt();
            if dist > self.aoi_radius_m {
                continue;
            }
            let score = e.importance.max(0.0) / (1.0 + dist / 50.0);
            let per_byte = score / e.bytes_per_update.max(1) as f32;
            scored.push((per_byte, e));
        }
        scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut remaining = self.bandwidth_bytes_per_s;
        let mut out = Vec::new();
        for (_, e) in scored {
            if remaining == 0 {
                break;
            }
            let desired = (e.bytes_per_update as f32 * e.max_rate_hz.max(0.0)) as u32;
            let granted = desired.min(remaining);
            if granted == 0 {
                continue;
            }
            remaining -= granted;
            out.push(Allocation {
                id: e.id,
                rate_hz: granted as f32 / e.bytes_per_update.max(1) as f32,
                bytes_per_s: granted,
            });
        }
        out
    }
}
