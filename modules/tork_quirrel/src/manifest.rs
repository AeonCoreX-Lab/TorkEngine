//! Script-module manifest for Quirrel (`.nut`) sources.
//!
//! Strict `key = value` text; unknown or duplicate keys are errors
//! (no silent partial acceptance). Quirrel-specific surface:
//! generator/class/coroutine capabilities must be declared, the VM
//! stack size (in value slots, as the VM is created with one) and
//! the cycle-collector threshold are manifest-visible because both
//! are real resource decisions for a reference-counted VM.
//!
//! ```text
//! name = gameplay_ai
//! version = 1.2.3
//! entry = main.nut
//! sources = main.nut, ai/patrol.nut
//! capabilities = classes, generators, hot_reload
//! stack_slots = 1024
//! gc_threshold = 4096
//! classes = Transform, Entity
//! imports = function log(string), generator function patrol(Transform) -> table
//! ```

use crate::error::{Error, Result};
use crate::value::{is_class_name, is_ident, FunctionKind, Signature};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Capability {
    Classes,
    Generators,
    Coroutines,
    HotReload,
    StaticAnalysis,
    BytecodeCache,
}

impl Capability {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Classes => "classes",
            Self::Generators => "generators",
            Self::Coroutines => "coroutines",
            Self::HotReload => "hot_reload",
            Self::StaticAnalysis => "static_analysis",
            Self::BytecodeCache => "bytecode_cache",
        }
    }
    fn parse(s: &str) -> Result<Self> {
        Ok(match s.trim() {
            "classes" => Self::Classes,
            "generators" => Self::Generators,
            "coroutines" => Self::Coroutines,
            "hot_reload" => Self::HotReload,
            "static_analysis" => Self::StaticAnalysis,
            "bytecode_cache" => Self::BytecodeCache,
            other => return Err(Error::Manifest(format!("unknown capability `{other}`"))),
        })
    }
}

pub const DEFAULT_STACK_SLOTS: u32 = 1024;
pub const DEFAULT_GC_THRESHOLD: u64 = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptManifest {
    pub name: String,
    pub version: (u32, u32, u32),
    pub entry: String,
    pub sources: Vec<String>,
    pub capabilities: BTreeSet<Capability>,
    /// VM value-stack size in slots (the VM is created with this).
    pub stack_slots: u32,
    /// Live refcounted objects that trigger a cycle collection.
    pub gc_threshold: u64,
    /// Host classes the script requires; checked against the registry.
    pub classes: Vec<String>,
    /// Host functions/generators the script requires; checked exactly.
    pub imports: Vec<Signature>,
}

impl ScriptManifest {
    pub fn has(&self, cap: Capability) -> bool {
        self.capabilities.contains(&cap)
    }
}

fn check_source_path(p: &str) -> Result<()> {
    if !p.ends_with(".nut")
        || p.starts_with('/')
        || p.contains('\\')
        || p.split('/').any(|c| c == ".." || c.is_empty())
    {
        return Err(Error::Manifest(format!(
            "invalid source path `{p}` (relative .nut path, no `..`)"
        )));
    }
    Ok(())
}

/// Split on top-level commas only (signatures contain commas).
fn split_top_level(value: &str) -> Vec<String> {
    let mut depth = 0i32;
    let mut cur = String::new();
    let mut parts = Vec::new();
    for ch in value.chars() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(ch);
    }
    if !cur.trim().is_empty() {
        parts.push(cur);
    }
    parts
}

impl ScriptManifest {
    pub fn parse(text: &str) -> Result<Self> {
        let (mut name, mut version, mut entry) = (None, None, None);
        let (mut sources, mut imports, mut classes) = (Vec::new(), Vec::new(), Vec::new());
        let mut capabilities: Option<BTreeSet<Capability>> = None;
        let mut stack_slots = DEFAULT_STACK_SLOTS;
        let mut gc_threshold = DEFAULT_GC_THRESHOLD;
        let mut seen = BTreeSet::new();

        for (i, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line
                .split_once('=')
                .ok_or_else(|| Error::Manifest(format!("line {}: expected `key = value`", i + 1)))?;
            let (key, value) = (key.trim(), value.trim());
            if !seen.insert(key.to_string()) {
                return Err(Error::Manifest(format!("duplicate key `{key}`")));
            }
            match key {
                "name" => {
                    if !is_ident(value) {
                        return Err(Error::Manifest(format!("invalid module name `{value}`")));
                    }
                    name = Some(value.to_string());
                }
                "version" => {
                    let parts: Vec<&str> = value.split('.').collect();
                    let num = |s: &str| s.parse::<u32>().ok();
                    version = match parts.as_slice() {
                        [a, b, c] => match (num(a), num(b), num(c)) {
                            (Some(a), Some(b), Some(c)) => Some((a, b, c)),
                            _ => None,
                        },
                        _ => None,
                    };
                    if version.is_none() {
                        return Err(Error::Manifest(format!(
                            "invalid version `{value}` (MAJOR.MINOR.PATCH)"
                        )));
                    }
                }
                "entry" => {
                    check_source_path(value)?;
                    entry = Some(value.to_string());
                }
                "sources" => {
                    for p in value.split(',').map(str::trim).filter(|p| !p.is_empty()) {
                        check_source_path(p)?;
                        if sources.iter().any(|s: &String| s == p) {
                            return Err(Error::Manifest(format!("duplicate source `{p}`")));
                        }
                        sources.push(p.to_string());
                    }
                }
                "capabilities" => {
                    let mut set = BTreeSet::new();
                    for p in value.split(',').map(str::trim).filter(|p| !p.is_empty()) {
                        if !set.insert(Capability::parse(p)?) {
                            return Err(Error::Manifest(format!("duplicate capability `{p}`")));
                        }
                    }
                    capabilities = Some(set);
                }
                "stack_slots" => {
                    stack_slots = value.parse::<u32>().map_err(|_| {
                        Error::Manifest(format!("invalid stack_slots `{value}`"))
                    })?;
                    if !(64..=1_000_000).contains(&stack_slots) {
                        return Err(Error::Manifest(format!(
                            "stack_slots {stack_slots} out of range 64..=1000000"
                        )));
                    }
                }
                "gc_threshold" => {
                    gc_threshold = value.parse::<u64>().map_err(|_| {
                        Error::Manifest(format!("invalid gc_threshold `{value}`"))
                    })?;
                    if gc_threshold < 16 {
                        return Err(Error::Manifest(format!(
                            "gc_threshold {gc_threshold} too small (minimum 16 objects)"
                        )));
                    }
                }
                "classes" => {
                    for p in value.split(',').map(str::trim).filter(|p| !p.is_empty()) {
                        if !is_class_name(p) {
                            return Err(Error::Manifest(format!(
                                "invalid host class name `{p}` (Capitalised)"
                            )));
                        }
                        if classes.iter().any(|c: &String| c == p) {
                            return Err(Error::Manifest(format!("duplicate class `{p}`")));
                        }
                        classes.push(p.to_string());
                    }
                }
                "imports" => {
                    for p in split_top_level(value) {
                        let sig: Signature = p.trim().parse()?;
                        if imports.iter().any(|s: &Signature| s.name == sig.name) {
                            return Err(Error::Manifest(format!(
                                "duplicate import `{}`",
                                sig.name
                            )));
                        }
                        imports.push(sig);
                    }
                }
                other => return Err(Error::Manifest(format!("unknown key `{other}`"))),
            }
        }

        let name = name.ok_or_else(|| Error::Manifest("missing `name`".into()))?;
        let version = version.ok_or_else(|| Error::Manifest("missing `version`".into()))?;
        let entry = entry.unwrap_or_else(|| "main.nut".to_string());
        if sources.is_empty() {
            sources.push(entry.clone());
        } else if !sources.contains(&entry) {
            return Err(Error::Manifest(format!("entry `{entry}` is not listed in sources")));
        }

        // Default capability set covers ordinary class/generator
        // scripts with hot reload. An explicit list is a contract:
        // imports/classes that need an undeclared capability fail.
        let capabilities = capabilities.unwrap_or_else(|| {
            [Capability::Classes, Capability::Generators, Capability::HotReload]
                .into_iter()
                .collect()
        });
        if !classes.is_empty() && !capabilities.contains(&Capability::Classes) {
            return Err(Error::Manifest(
                "manifest declares host classes but not the `classes` capability".into(),
            ));
        }
        if imports.iter().any(|s| s.kind == FunctionKind::Generator)
            && !capabilities.contains(&Capability::Generators)
        {
            return Err(Error::Manifest(
                "manifest imports a generator function but not the `generators` capability"
                    .into(),
            ));
        }

        Ok(Self {
            name,
            version,
            entry,
            sources,
            capabilities,
            stack_slots,
            gc_threshold,
            classes,
            imports,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "name = gameplay_ai\nversion = 1.2.3\nentry = main.nut\n\
        sources = main.nut, ai/patrol.nut\ncapabilities = classes, generators, hot_reload, static_analysis\n\
        stack_slots = 2048\ngc_threshold = 8192\nclasses = Transform\n\
        imports = function log(string), generator function patrol(Transform) -> table\n";

    #[test]
    fn parses_quirrel_manifest() {
        let m = ScriptManifest::parse(GOOD).unwrap();
        assert_eq!(m.name, "gameplay_ai");
        assert_eq!(m.version, (1, 2, 3));
        assert_eq!(m.sources.len(), 2);
        assert_eq!(m.imports.len(), 2);
        assert_eq!(m.imports[1].kind, FunctionKind::Generator);
        assert_eq!(m.stack_slots, 2048);
        assert_eq!(m.gc_threshold, 8192);
        assert!(m.has(Capability::StaticAnalysis));
        assert!(!m.has(Capability::Coroutines));
    }

    #[test]
    fn defaults_and_rejections() {
        let m = ScriptManifest::parse("name = x\nversion = 0.1.0\n").unwrap();
        assert_eq!(m.entry, "main.nut");
        assert_eq!(m.stack_slots, DEFAULT_STACK_SLOTS);
        assert!(m.has(Capability::Generators));

        assert!(ScriptManifest::parse("name = x\nversion = 1.0\n").is_err());
        assert!(ScriptManifest::parse("name = x\nversion = 1.0.0\nbogus = 1\n").is_err());
        assert!(ScriptManifest::parse("name = x\nname = y\nversion = 1.0.0\n").is_err());
        assert!(ScriptManifest::parse("name = x\nversion = 1.0.0\nentry = ../evil.nut\n").is_err());
        assert!(ScriptManifest::parse("name = x\nversion = 1.0.0\nentry = main.lua\n").is_err());
        assert!(ScriptManifest::parse("name = x\nversion = 1.0.0\nstack_slots = 8\n").is_err());
        assert!(ScriptManifest::parse("name = x\nversion = 1.0.0\ngc_threshold = 1\n").is_err());
        assert!(ScriptManifest::parse("version = 1.0.0\n").is_err());
        // Explicit capabilities are a contract.
        assert!(ScriptManifest::parse(
            "name = x\nversion = 1.0.0\ncapabilities = classes\n\
             imports = generator function g() -> integer\n"
        )
        .is_err());
        assert!(ScriptManifest::parse(
            "name = x\nversion = 1.0.0\ncapabilities = generators\nclasses = Transform\n"
        )
        .is_err());
    }
}
