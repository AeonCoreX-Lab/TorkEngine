//! The streaming manager: registry, residency, VRAM budget with LRU
//! eviction, and the prioritised async request queue.
//!
//! This is a state machine and planner. It performs no IO and no GPU
//! work: the caller drains [`StreamRequest`]s, loads the bytes however
//! it likes, uploads them, and reports completion back. Residency here
//! is the manager's model of what the caller has uploaded.

use crate::error::{Result, TexStreamError};
use crate::mip::{desired_mip, MipPolicy, Observation};
use crate::request::{priority_score, CompletionEvent, RequestState, StreamRequest};
use crate::texture::TextureDesc;
use std::collections::HashMap;

struct TextureState {
    desc: TextureDesc,
    resident: Vec<bool>,
    last_used: Vec<u64>,
    desired: u32,
    observed: bool,
}

impl TextureState {
    fn levels(&self) -> u32 {
        self.desc.levels()
    }
    fn coarsest(&self) -> u32 {
        self.levels() - 1
    }
    /// Finest level `l` such that every level `l..=coarsest` is
    /// resident — the best quality the texture can actually sample at.
    fn best_resident(&self) -> Option<u32> {
        if !self.resident[self.coarsest() as usize] {
            return None;
        }
        let mut best = self.coarsest();
        while best > 0 && self.resident[(best - 1) as usize] {
            best -= 1;
        }
        Some(best)
    }
}

/// Residency and queue statistics.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ResidencyStats {
    pub textures: usize,
    pub resident_mips: usize,
    pub resident_bytes: u64,
    pub budget_bytes: u64,
    /// Bytes over budget that could not be evicted (pinned textures and
    /// coarsest-mip anchors). Zero in the normal case.
    pub over_budget_bytes: u64,
    pub queued_requests: usize,
    pub in_flight_requests: usize,
    pub completed_requests: u64,
    pub failed_requests: u64,
    pub evictions: u64,
    pub bytes_evicted: u64,
    /// Observed textures whose best resident mip meets the desired mip.
    pub textures_at_desired: usize,
    pub textures_observed: usize,
}

/// Result of one `update` (camera observation) pass.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UpdateReport {
    pub observed: usize,
    pub unknown: usize,
    pub enqueued: usize,
}

/// Result of a budget enforcement pass.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EvictionReport {
    pub evicted: Vec<(u64, u32, u64)>, // (texture, level, bytes)
    pub bytes_freed: u64,
    pub over_budget_bytes: u64,
}

/// The texture streaming manager. Single-threaded; call `update` once
/// per frame with the visible set, drain requests to the loader, and
/// feed completions back as they land.
pub struct TextureStreamManager {
    textures: HashMap<u64, TextureState>,
    requests: Vec<StreamRequest>,
    completions: Vec<CompletionEvent>,
    budget_bytes: u64,
    resident_bytes: u64,
    policy: MipPolicy,
    tick: u64,
    completed: u64,
    failed: u64,
    evictions: u64,
    bytes_evicted: u64,
}

impl TextureStreamManager {
    pub fn new(budget_bytes: u64) -> Self {
        Self::with_policy(budget_bytes, MipPolicy::default())
    }

    pub fn with_policy(budget_bytes: u64, policy: MipPolicy) -> Self {
        Self {
            textures: HashMap::new(),
            requests: Vec::new(),
            completions: Vec::new(),
            budget_bytes,
            resident_bytes: 0,
            policy,
            tick: 0,
            completed: 0,
            failed: 0,
            evictions: 0,
            bytes_evicted: 0,
        }
    }

    pub fn policy(&self) -> MipPolicy {
        self.policy
    }
    pub fn set_policy(&mut self, policy: MipPolicy) {
        self.policy = policy;
    }
    pub fn budget_bytes(&self) -> u64 {
        self.budget_bytes
    }
    pub fn resident_bytes(&self) -> u64 {
        self.resident_bytes
    }

    /// Register a texture. Its coarsest mip is taken as resident from
    /// the start (the always-sampleable anchor every streaming system
    /// keeps), and charged against the budget.
    pub fn register(&mut self, desc: TextureDesc) -> Result<()> {
        desc.validate()?;
        if self.textures.contains_key(&desc.id) {
            return Err(TexStreamError::DuplicateTexture(desc.id));
        }
        let levels = desc.levels();
        let mut resident = vec![false; levels as usize];
        resident[(levels - 1) as usize] = true;
        self.resident_bytes += desc.mip_bytes(levels - 1);
        self.tick += 1;
        let last_used = vec![self.tick; levels as usize];
        self.textures.insert(
            desc.id,
            TextureState { desc, resident, last_used, desired: levels - 1, observed: false },
        );
        Ok(())
    }

    /// Remove a texture, cancelling its queued/in-flight requests and
    /// freeing its resident bytes from the budget accounting. Returns
    /// the bytes freed.
    pub fn unregister(&mut self, id: u64) -> Result<u64> {
        let state = self
            .textures
            .remove(&id)
            .ok_or(TexStreamError::UnknownTexture(id))?;
        let freed: u64 = (0..state.levels())
            .filter(|&l| state.resident[l as usize])
            .map(|l| state.desc.mip_bytes(l))
            .sum();
        self.resident_bytes -= freed;
        self.requests.retain(|r| r.texture != id);
        Ok(freed)
    }

    pub fn is_registered(&self, id: u64) -> bool {
        self.textures.contains_key(&id)
    }

    fn state(&self, id: u64) -> Result<&TextureState> {
        self.textures.get(&id).ok_or(TexStreamError::UnknownTexture(id))
    }

    pub fn desired_level(&self, id: u64) -> Result<u32> {
        Ok(self.state(id)?.desired)
    }

    pub fn is_resident(&self, id: u64, level: u32) -> Result<bool> {
        let s = self.state(id)?;
        if level >= s.levels() {
            return Err(TexStreamError::InvalidMipLevel {
                texture: id,
                level,
                levels: s.levels(),
            });
        }
        Ok(s.resident[level as usize])
    }

    pub fn resident_levels(&self, id: u64) -> Result<Vec<u32>> {
        let s = self.state(id)?;
        Ok((0..s.levels()).filter(|&l| s.resident[l as usize]).collect())
    }

    /// Finest level the texture can actually sample at right now.
    pub fn best_resident_level(&self, id: u64) -> Result<Option<u32>> {
        Ok(self.state(id)?.best_resident())
    }

    /// Manually mark a mip resident (e.g. uploaded outside streaming).
    pub fn mark_resident(&mut self, id: u64, level: u32) -> Result<()> {
        self.tick += 1;
        let tick = self.tick;
        let s = self
            .textures
            .get_mut(&id)
            .ok_or(TexStreamError::UnknownTexture(id))?;
        if level >= s.levels() {
            return Err(TexStreamError::InvalidMipLevel {
                texture: id,
                level,
                levels: s.levels(),
            });
        }
        if !s.resident[level as usize] {
            s.resident[level as usize] = true;
            self.resident_bytes += s.desc.mip_bytes(level);
        }
        s.last_used[level as usize] = tick;
        Ok(())
    }

    /// Record that a texture was used this frame (refreshes LRU order
    /// for its resident tail).
    pub fn touch(&mut self, id: u64) -> Result<()> {
        self.tick += 1;
        let tick = self.tick;
        let s = self
            .textures
            .get_mut(&id)
            .ok_or(TexStreamError::UnknownTexture(id))?;
        for l in 0..s.levels() {
            if s.resident[l as usize] {
                s.last_used[l as usize] = tick;
            }
        }
        Ok(())
    }

    /// One frame of camera observations: recompute desired mips, refresh
    /// LRU for visible resident mips, enqueue requests for missing mips
    /// in the desired tail, then enforce the VRAM budget.
    pub fn update(&mut self, observations: &[Observation]) -> UpdateReport {
        self.tick += 1;
        let tick = self.tick;
        let mut report = UpdateReport::default();
        for obs in observations {
            let Some(s) = self.textures.get_mut(&obs.texture) else {
                report.unknown += 1;
                continue;
            };
            report.observed += 1;
            s.observed = true;
            s.desired = desired_mip(&s.desc, obs, &self.policy);
            let desired = s.desired;
            for l in desired..s.levels() {
                if s.resident[l as usize] {
                    s.last_used[l as usize] = tick;
                }
            }
            // Enqueue missing tail mips, coarsest first so a usable
            // image lands before refinement.
            for level in (desired..s.levels()).rev() {
                if s.resident[level as usize] {
                    continue;
                }
                let priority = priority_score(obs.screen_coverage, obs.distance_m, level);
                if let Some(existing) = self
                    .requests
                    .iter_mut()
                    .find(|r| r.texture == obs.texture && r.level == level)
                {
                    existing.priority = existing.priority.max(priority);
                } else {
                    self.requests.push(StreamRequest {
                        texture: obs.texture,
                        level,
                        bytes: s.desc.mip_bytes(level),
                        priority,
                        state: RequestState::Queued,
                    });
                    report.enqueued += 1;
                }
            }
        }
        self.enforce_budget_inner(None);
        report
    }

    /// Take up to `max_items` queued requests (highest priority first),
    /// optionally bounded by total bytes, moving them to in-flight.
    /// A request larger than the whole byte budget is skipped, not
    /// started, so smaller work behind it can still proceed.
    pub fn poll_requests(
        &mut self,
        max_items: usize,
        max_bytes: Option<u64>,
    ) -> Vec<StreamRequest> {
        self.requests.sort_by(|a, b| {
            b.priority
                .partial_cmp(&a.priority)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.texture.cmp(&b.texture))
                .then(b.level.cmp(&a.level))
        });
        let mut taken = Vec::new();
        let mut bytes = 0u64;
        for req in self.requests.iter_mut() {
            if taken.len() >= max_items {
                break;
            }
            if req.state != RequestState::Queued {
                continue;
            }
            if let Some(cap) = max_bytes {
                if bytes + req.bytes > cap {
                    continue;
                }
            }
            req.state = RequestState::InFlight;
            bytes += req.bytes;
            taken.push(*req);
        }
        taken
    }

    /// Queued (not yet polled) requests in priority order, for
    /// inspection without consuming them.
    pub fn queued_requests(&self) -> Vec<StreamRequest> {
        let mut queued: Vec<StreamRequest> = self
            .requests
            .iter()
            .filter(|r| r.state == RequestState::Queued)
            .copied()
            .collect();
        queued.sort_by(|a, b| {
            b.priority
                .partial_cmp(&a.priority)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.texture.cmp(&b.texture))
                .then(b.level.cmp(&a.level))
        });
        queued
    }

    /// Report a polled request finished. On success the mip becomes
    /// resident, the budget is enforced (evicting LRU mips elsewhere),
    /// and a completion event is queued for [`Self::poll_completions`].
    pub fn complete_request(
        &mut self,
        texture: u64,
        level: u32,
        success: bool,
    ) -> Result<CompletionEvent> {
        let idx = self
            .requests
            .iter()
            .position(|r| {
                r.texture == texture && r.level == level && r.state == RequestState::InFlight
            })
            .ok_or(TexStreamError::NotInFlight { texture, level })?;
        let req = self.requests.remove(idx);
        if success {
            self.mark_resident(texture, level)?;
            self.completed += 1;
            // Protect the just-loaded mip from its own enforcement pass.
            self.enforce_budget_inner(Some((texture, level)));
        } else {
            self.failed += 1;
        }
        let event = CompletionEvent { texture, level, bytes: req.bytes, success };
        self.completions.push(event);
        Ok(event)
    }

    /// Drain completion events since the last call (polling-style
    /// change notification for the renderer / UI).
    pub fn poll_completions(&mut self) -> Vec<CompletionEvent> {
        std::mem::take(&mut self.completions)
    }

    /// Cancel queued (not in-flight) requests for one texture, e.g. it
    /// left the visible set. Returns how many were cancelled.
    pub fn cancel_queued(&mut self, texture: u64) -> usize {
        let before = self.requests.len();
        self.requests
            .retain(|r| !(r.texture == texture && r.state == RequestState::Queued));
        before - self.requests.len()
    }

    /// Change the VRAM budget and enforce it immediately.
    pub fn set_budget(&mut self, budget_bytes: u64) -> EvictionReport {
        self.budget_bytes = budget_bytes;
        self.enforce_budget_inner(None)
    }

    /// Evict resident mips until within budget. Order: mips finer than
    /// desired (no longer wanted) first, then wanted mips, each group
    /// least-recently-used first. Pinned textures and each texture's
    /// coarsest mip are never evicted; if only those remain and the
    /// budget is still exceeded, the overage is reported, not hidden.
    pub fn enforce_budget(&mut self) -> EvictionReport {
        self.enforce_budget_inner(None)
    }

    fn enforce_budget_inner(&mut self, protect: Option<(u64, u32)>) -> EvictionReport {
        let mut report = EvictionReport::default();
        while self.resident_bytes > self.budget_bytes {
            // Find the best eviction candidate.
            let mut best: Option<(bool, u64, u64, u32)> = None; // (wanted, last_used, id, level)
            for (id, s) in &self.textures {
                if s.desc.pinned {
                    continue;
                }
                for level in 0..s.coarsest() {
                    if !s.resident[level as usize] {
                        continue;
                    }
                    if protect == Some((*id, level)) {
                        continue;
                    }
                    let wanted = level >= s.desired;
                    let cand = (wanted, s.last_used[level as usize], *id, level);
                    if best.map(|b| cand < b).unwrap_or(true) {
                        best = Some(cand);
                    }
                }
            }
            let Some((_, _, id, level)) = best else { break };
            let s = self.textures.get_mut(&id).unwrap();
            s.resident[level as usize] = false;
            let bytes = s.desc.mip_bytes(level);
            self.resident_bytes -= bytes;
            self.evictions += 1;
            self.bytes_evicted += bytes;
            report.bytes_freed += bytes;
            report.evicted.push((id, level, bytes));
        }
        report.over_budget_bytes = self.resident_bytes.saturating_sub(self.budget_bytes);
        report
    }

    pub fn stats(&self) -> ResidencyStats {
        let mut resident_mips = 0;
        let mut at_desired = 0;
        let mut observed = 0;
        for s in self.textures.values() {
            resident_mips += s.resident.iter().filter(|&&r| r).count();
            if s.observed {
                observed += 1;
                if s.best_resident().map(|b| b <= s.desired).unwrap_or(false) {
                    at_desired += 1;
                }
            }
        }
        ResidencyStats {
            textures: self.textures.len(),
            resident_mips,
            resident_bytes: self.resident_bytes,
            budget_bytes: self.budget_bytes,
            over_budget_bytes: self.resident_bytes.saturating_sub(self.budget_bytes),
            queued_requests: self
                .requests
                .iter()
                .filter(|r| r.state == RequestState::Queued)
                .count(),
            in_flight_requests: self
                .requests
                .iter()
                .filter(|r| r.state == RequestState::InFlight)
                .count(),
            completed_requests: self.completed,
            failed_requests: self.failed,
            evictions: self.evictions,
            bytes_evicted: self.bytes_evicted,
            textures_at_desired: at_desired,
            textures_observed: observed,
        }
    }
}
