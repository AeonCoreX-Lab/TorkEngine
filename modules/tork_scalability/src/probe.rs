//! Hardware probe data and tier scoring.
//!
//! The platform layer fills [`HardwareProbe`] from OS/Godot queries
//! (RenderingDevice adapter info, OS memory, processor count).
//! This module only reduces that data to a score. The score is a
//! documented heuristic, not a benchmark: it exists to pick a
//! sensible starting tier, and the runtime controller corrects it
//! from measured frame times.

/// Coarse GPU class as reported/classified by the platform layer.
/// Integrated parts share system RAM; discrete classes are ordered
/// by typical capability, not by any single vendor's naming.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GpuClass {
    Integrated,
    Entry,
    Mid,
    High,
    Enthusiast,
}

impl GpuClass {
    /// Base score contribution of the class, before VRAM/CPU/RAM
    /// adjustments. Spacing leaves room for those to move a machine
    /// within, but rarely across, classes.
    pub fn base_score(&self) -> f32 {
        match self {
            GpuClass::Integrated => 10.0,
            GpuClass::Entry => 30.0,
            GpuClass::Mid => 55.0,
            GpuClass::High => 80.0,
            GpuClass::Enthusiast => 105.0,
        }
    }
}

/// What the machine reports. Zeroes mean "unknown" and score
/// conservatively (an unknown machine starts low; the runtime
/// controller can raise it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HardwareProbe {
    /// Dedicated VRAM in MiB. 0 for integrated/unknown.
    pub vram_mb: u32,
    /// System RAM in MiB. 0 = unknown.
    pub ram_mb: u32,
    /// Physical CPU cores. 0 = unknown.
    pub cpu_cores: u32,
    /// Logical CPU threads. 0 = unknown.
    pub cpu_threads: u32,
    pub gpu_class: GpuClass,
}

impl Default for HardwareProbe {
    fn default() -> Self {
        HardwareProbe {
            vram_mb: 0,
            ram_mb: 0,
            cpu_cores: 0,
            cpu_threads: 0,
            gpu_class: GpuClass::Integrated,
        }
    }
}

impl HardwareProbe {
    /// Tier score, roughly 0..=140. Composition:
    ///
    /// - GPU class base (10..105) — the dominant term.
    /// - VRAM: +2 per GiB up to +16 (8 GiB); integrated parts with
    ///   no dedicated VRAM get nothing here.
    /// - CPU cores: +1 per core up to +8.
    /// - RAM: +0.25 per GiB up to +4 (16 GiB).
    ///
    /// Unknown (zero) fields contribute 0.
    pub fn score(&self) -> f32 {
        let vram = (self.vram_mb as f32 / 1024.0 * 2.0).min(16.0);
        let cores = (self.cpu_cores as f32).min(8.0);
        let ram = (self.ram_mb as f32 / 1024.0 * 0.25).min(4.0);
        self.gpu_class.base_score() + vram + cores + ram
    }

    /// Effective VRAM budget in MiB: dedicated VRAM when present,
    /// otherwise a conservative quarter of system RAM (integrated
    /// GPUs share it with everything else), else 0.
    pub fn effective_vram_mb(&self) -> u32 {
        if self.vram_mb > 0 {
            self.vram_mb
        } else {
            self.ram_mb / 4
        }
    }
}
