//! Dependency resolution over a module index.
//!
//! The index is the set of manifests the hub knows about (from the
//! prebuilt repository listing, the offline cache, or both). The
//! resolver picks the highest version satisfying every requirement,
//! checks engine/platform compatibility, refuses to pull a
//! `never_default` module in implicitly, and returns a
//! deterministic install order (dependencies first).

use crate::manifest::Manifest;
use crate::version::{Version, VersionReq};
use std::collections::BTreeMap;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolveError {
    UnknownModule(String),
    NoMatchingVersion { name: String, req: String },
    IncompatibleEngine { name: String, version: Version, engine: Version },
    UnsupportedPlatform { name: String, platform: String },
    /// A restricted module would be enabled only as a side effect
    /// of another module's dependency. It must be requested
    /// explicitly by the developer instead.
    NeverDefaultImplicit(String),
    Cycle(Vec<String>),
    Conflict { name: String, reqs: Vec<String> },
}

impl fmt::Display for ResolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ResolveError::UnknownModule(n) => write!(f, "unknown module '{n}'"),
            ResolveError::NoMatchingVersion { name, req } => {
                write!(f, "no version of '{name}' satisfies '{req}'")
            }
            ResolveError::IncompatibleEngine { name, version, engine } => write!(
                f,
                "module '{name}' {version} is not compatible with engine {engine}"
            ),
            ResolveError::UnsupportedPlatform { name, platform } => {
                write!(f, "module '{name}' does not support platform '{platform}'")
            }
            ResolveError::NeverDefaultImplicit(n) => write!(
                f,
                "module '{n}' is never-default and must be enabled explicitly, not pulled in as a dependency"
            ),
            ResolveError::Cycle(path) => write!(f, "dependency cycle: {}", path.join(" -> ")),
            ResolveError::Conflict { name, reqs } => {
                write!(f, "conflicting requirements for '{name}': {}", reqs.join(", "))
            }
        }
    }
}
impl std::error::Error for ResolveError {}

#[derive(Clone, Debug, Default)]
pub struct Index {
    by_name: BTreeMap<String, Vec<Manifest>>,
}

impl Index {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, manifest: Manifest) {
        let versions = self.by_name.entry(manifest.name.clone()).or_default();
        versions.retain(|m| m.version != manifest.version);
        versions.push(manifest);
        versions.sort_by_key(|m| m.version);
    }

    pub fn get(&self, name: &str) -> Option<&[Manifest]> {
        self.by_name.get(name).map(|v| v.as_slice())
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.by_name.keys().map(|s| s.as_str())
    }

    pub fn len(&self) -> usize {
        self.by_name.values().map(|v| v.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }
}

#[derive(Clone, Debug)]
pub struct Resolution {
    /// Install order: dependencies before dependents.
    pub order: Vec<Manifest>,
}

impl Resolution {
    pub fn get(&self, name: &str) -> Option<&Manifest> {
        self.order.iter().find(|m| m.name == name)
    }

    /// Total download size of the prebuilt artifacts that carry a
    /// declared size. Builtin/source modules contribute zero.
    pub fn download_bytes(&self) -> u64 {
        self.order
            .iter()
            .filter(|m| m.distribution == crate::manifest::Distribution::Prebuilt)
            .filter_map(|m| m.size_bytes)
            .sum()
    }
}

pub struct Resolver<'a> {
    index: &'a Index,
    engine: Version,
    platform: String,
}

impl<'a> Resolver<'a> {
    pub fn new(index: &'a Index, engine: Version, platform: impl Into<String>) -> Self {
        Self { index, engine, platform: platform.into() }
    }

    /// Resolve explicit requests: `(module name, requirement)`.
    /// Explicitly requesting a never-default module is allowed;
    /// reaching one only through dependencies is not.
    pub fn resolve(&self, requests: &[(&str, &str)]) -> Result<Resolution, ResolveError> {
        let mut wanted: BTreeMap<String, Vec<VersionReq>> = BTreeMap::new();
        let mut explicit: Vec<String> = Vec::new();
        for (name, req) in requests {
            let req = VersionReq::parse(req)
                .map_err(|e| ResolveError::NoMatchingVersion { name: name.to_string(), req: e })?;
            wanted.entry(name.to_string()).or_default().push(req);
            explicit.push(name.to_string());
        }

        // Fixpoint: choose versions, merge their dependency
        // requirements, repeat until the selection is stable.
        let mut selected: BTreeMap<String, Manifest> = BTreeMap::new();
        loop {
            let mut changed = false;
            let names: Vec<String> = wanted.keys().cloned().collect();
            for name in names {
                let reqs = &wanted[&name];
                let chosen = self.choose(&name, reqs)?;
                if selected.get(&name).map(|m| m.version) != Some(chosen.version) {
                    changed = true;
                }
                for (dep, req) in &chosen.dependencies {
                    let entry = wanted.entry(dep.clone()).or_default();
                    if !entry.iter().any(|r| r.raw == req.raw) {
                        entry.push(req.clone());
                        changed = true;
                    }
                }
                selected.insert(name, chosen);
            }
            if !changed {
                break;
            }
        }

        for manifest in selected.values() {
            if manifest.never_default && !explicit.contains(&manifest.name) {
                return Err(ResolveError::NeverDefaultImplicit(manifest.name.clone()));
            }
        }

        let order = topo_sort(&selected)?;
        Ok(Resolution { order })
    }

    fn choose(&self, name: &str, reqs: &[VersionReq]) -> Result<Manifest, ResolveError> {
        let versions = self
            .index
            .get(name)
            .ok_or_else(|| ResolveError::UnknownModule(name.to_string()))?;
        let matching: Vec<&Manifest> = versions
            .iter()
            .filter(|m| reqs.iter().all(|r| r.matches(&m.version)))
            .collect();
        let chosen = matching.iter().max_by_key(|m| m.version).ok_or_else(|| {
            if reqs.len() > 1 {
                ResolveError::Conflict {
                    name: name.to_string(),
                    reqs: reqs.iter().map(|r| r.raw.clone()).collect(),
                }
            } else {
                ResolveError::NoMatchingVersion {
                    name: name.to_string(),
                    req: reqs.first().map(|r| r.raw.clone()).unwrap_or_default(),
                }
            }
        })?;
        if !chosen.engine_req.matches(&self.engine) {
            return Err(ResolveError::IncompatibleEngine {
                name: name.to_string(),
                version: chosen.version,
                engine: self.engine,
            });
        }
        if !chosen.supports_platform(&self.platform) {
            return Err(ResolveError::UnsupportedPlatform {
                name: name.to_string(),
                platform: self.platform.clone(),
            });
        }
        Ok((*chosen).clone())
    }
}

fn topo_sort(selected: &BTreeMap<String, Manifest>) -> Result<Vec<Manifest>, ResolveError> {
    #[derive(Clone, Copy, PartialEq)]
    enum Mark {
        Visiting,
        Done,
    }
    fn visit(
        name: &str,
        selected: &BTreeMap<String, Manifest>,
        marks: &mut BTreeMap<String, Mark>,
        stack: &mut Vec<String>,
        out: &mut Vec<Manifest>,
    ) -> Result<(), ResolveError> {
        match marks.get(name) {
            Some(Mark::Done) => return Ok(()),
            Some(Mark::Visiting) => {
                let mut cycle = stack.clone();
                cycle.push(name.to_string());
                return Err(ResolveError::Cycle(cycle));
            }
            None => {}
        }
        let manifest = &selected[name];
        marks.insert(name.to_string(), Mark::Visiting);
        stack.push(name.to_string());
        for dep in manifest.dependencies.keys() {
            if selected.contains_key(dep) {
                visit(dep, selected, marks, stack, out)?;
            }
        }
        stack.pop();
        marks.insert(name.to_string(), Mark::Done);
        out.push(manifest.clone());
        Ok(())
    }

    let mut marks = BTreeMap::new();
    let mut out = Vec::new();
    for name in selected.keys() {
        visit(name, selected, &mut marks, &mut Vec::new(), &mut out)?;
    }
    Ok(out)
}
