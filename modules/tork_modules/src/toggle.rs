//! Two-tier module on/off (user decision 2026-12-26).
//!
//! - Heavy native/GPU backends: compile-time feature flags.
//!   Off means not built at all — no binary weight, no licence
//!   surface. Changing one needs a rebuild.
//! - Ordinary modules: runtime toggle from an editor tick.
//!   No rebuild; the tick state is saved in the project config
//!   (`tork_modules.cfg`, one `Name = on|off` line per module).
//! - Export ships only enabled modules: [`ModuleSet::export_manifest`]
//!   lists exactly what goes into the exported game, and
//!   [`ModuleSet::compile_flags`] lists the feature flags the
//!   export build must use.
//!
//! Standing rules enforced here: NVIDIA FleX and Intel XeSS are
//! never enabled by default; default physics stays Jolt (that
//! selection lives in `tork_physics`, not here). Scripting
//! default (user decision 2026-12-26): daslang is enabled by
//! default and GDScript (built into the Godot foundation)
//! stays on alongside it — neither replaces the other.

use crate::{Module, ToggleTier, MODULES};
use std::collections::BTreeMap;
use std::fmt::Write as _;

#[derive(Clone, Debug, Default)]
pub struct ModuleSet {
    enabled: BTreeMap<&'static str, bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToggleError {
    UnknownModule(String),
    BadLine(String),
    /// A compile-time module was toggled through the runtime
    /// path; it needs a rebuild with a different feature set.
    NeedsRebuild(&'static str),
}

impl std::fmt::Display for ToggleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownModule(n) => write!(f, "unknown module: {n}"),
            Self::BadLine(l) => write!(f, "bad config line: {l}"),
            Self::NeedsRebuild(n) => {
                write!(f, "{n} is compile-time; change its feature flag and rebuild")
            }
        }
    }
}
impl std::error::Error for ToggleError {}

impl ModuleSet {
    /// Editor defaults: integrated runtime modules on; compile-time
    /// backends off until explicitly ticked+built, except daslang
    /// Scripting, which defaults on (GDScript stays on alongside).
    pub fn defaults() -> Self {
        Self {
            enabled: MODULES.iter().map(|m| (m.name, m.default_enabled)).collect(),
        }
    }

    pub fn is_enabled(&self, name: &str) -> bool {
        crate::find(name)
            .and_then(|m| self.enabled.get(m.name).copied())
            .unwrap_or(false)
    }

    /// Runtime tick (editor checkbox). Compile-time modules are
    /// rejected here so the editor can show "needs rebuild"
    /// instead of silently doing nothing.
    pub fn set_runtime(&mut self, name: &str, on: bool) -> Result<(), ToggleError> {
        let m = lookup(name)?;
        if m.tier == ToggleTier::CompileTime {
            return Err(ToggleError::NeedsRebuild(m.name));
        }
        self.enabled.insert(m.name, on);
        Ok(())
    }

    /// Record a compile-time selection (project build settings).
    /// Takes effect at the next build/export, not live.
    pub fn set_compile_time(&mut self, name: &str, on: bool) -> Result<(), ToggleError> {
        let m = lookup(name)?;
        self.enabled.insert(m.name, on);
        Ok(())
    }

    pub fn enabled_modules(&self) -> Vec<&'static Module> {
        MODULES
            .iter()
            .filter(|m| self.enabled.get(m.name).copied().unwrap_or(false))
            .collect()
    }

    /// Cargo-style feature flags for the export build: only the
    /// enabled compile-time backends. Runtime modules need no
    /// flag — they are already in the binary and ticked by config.
    pub fn compile_flags(&self) -> Vec<String> {
        self.enabled_modules()
            .iter()
            .filter(|m| m.tier == ToggleTier::CompileTime)
            .map(|m| feature_name(m.name))
            .collect()
    }

    /// What export ships: enabled modules only, one per line,
    /// `name<TAB>tier`. Disabled modules are absent, so their
    /// assets/code never enter the exported game.
    pub fn export_manifest(&self) -> String {
        let mut out = String::new();
        for m in self.enabled_modules() {
            let tier = match m.tier {
                ToggleTier::CompileTime => "compile-time",
                ToggleTier::Runtime => "runtime",
            };
            let _ = writeln!(out, "{}\t{}", m.name, tier);
        }
        out
    }

    /// Save editor ticks: `Name = on|off` lines, `#` comments.
    pub fn to_config(&self) -> String {
        let mut out = String::from("# TorkEngine module ticks (editor-managed)\n");
        for m in MODULES {
            let on = self.enabled.get(m.name).copied().unwrap_or(false);
            let _ = writeln!(out, "{} = {}", m.name, if on { "on" } else { "off" });
        }
        out
    }

    pub fn from_config(text: &str) -> Result<Self, ToggleError> {
        let mut set = Self::defaults();
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (name, value) = line
                .split_once('=')
                .ok_or_else(|| ToggleError::BadLine(raw.to_string()))?;
            let m = lookup(name.trim())?;
            let on = match value.trim() {
                "on" | "true" => true,
                "off" | "false" => false,
                _ => return Err(ToggleError::BadLine(raw.to_string())),
            };
            set.enabled.insert(m.name, on);
        }
        Ok(set)
    }
}

fn lookup(name: &str) -> Result<&'static Module, ToggleError> {
    crate::find(name).ok_or_else(|| ToggleError::UnknownModule(name.to_string()))
}

/// `Steam Audio` -> `steam-audio`, `FidelityFX FSR 3.1` ->
/// `fidelityfx-fsr-3-1`.
pub fn feature_name(module_name: &str) -> String {
    let mut out = String::new();
    for c in module_name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_string()
}
