//! tork_assets — asset dependency graph + incremental cooking.
//!
//! Godot imports assets per-file with no explicit dependency graph;
//! O3DE's Asset Processor cooks by dependency. Own implementation:
//! register assets with dependencies and a content hash, compute a
//! topological cook order, and on change recook only the affected
//! subtree (changed asset + transitive dependents).

use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub path: String,
    pub kind: String,
    pub hash: u64,
    pub deps: Vec<String>,
}

/// FNV-1a 64-bit content hash (stable across runs/platforms).
pub fn content_hash(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

#[derive(Default)]
pub struct AssetGraph {
    assets: HashMap<String, Asset>,
    /// Reverse edges: path -> assets that depend on it.
    dependents: HashMap<String, Vec<String>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum GraphError {
    MissingDependency { asset: String, dep: String },
    Cycle(Vec<String>),
}

impl AssetGraph {
    pub fn new() -> Self { Self::default() }

    pub fn register(&mut self, asset: Asset) {
        for dep in &asset.deps {
            let list = self.dependents.entry(dep.clone()).or_default();
            if !list.contains(&asset.path) {
                list.push(asset.path.clone());
            }
        }
        self.assets.insert(asset.path.clone(), asset);
    }

    pub fn get(&self, path: &str) -> Option<&Asset> { self.assets.get(path) }
    pub fn len(&self) -> usize { self.assets.len() }
    pub fn is_empty(&self) -> bool { self.assets.is_empty() }

    /// Topological cook order (dependencies first). Deterministic:
    /// ready set processed in sorted path order.
    pub fn cook_order(&self) -> Result<Vec<String>, GraphError> {
        for asset in self.assets.values() {
            for dep in &asset.deps {
                if !self.assets.contains_key(dep) {
                    return Err(GraphError::MissingDependency {
                        asset: asset.path.clone(),
                        dep: dep.clone(),
                    });
                }
            }
        }
        let mut indegree: HashMap<&str, usize> = self.assets.values()
            .map(|a| (a.path.as_str(), a.deps.len())).collect();
        let mut ready: std::collections::BTreeSet<&str> = indegree.iter()
            .filter(|(_, &d)| d == 0).map(|(&p, _)| p).collect();
        let mut order = Vec::with_capacity(self.assets.len());
        while let Some(path) = ready.iter().next().copied() {
            ready.remove(path);
            order.push(path.to_string());
            if let Some(deps) = self.dependents.get(path) {
                for dependent in deps {
                    let d = indegree.get_mut(dependent.as_str()).unwrap();
                    *d -= 1;
                    if *d == 0 { ready.insert(dependent.as_str()); }
                }
            }
        }
        if order.len() != self.assets.len() {
            let in_cycle: Vec<String> = indegree.iter()
                .filter(|(_, &d)| d > 0).map(|(&p, _)| p.to_string()).collect();
            return Err(GraphError::Cycle(in_cycle));
        }
        Ok(order)
    }

    /// Assets to recook when `changed` paths change: the changed set
    /// plus all transitive dependents, in cook order.
    pub fn affected(&self, changed: &[&str]) -> Result<Vec<String>, GraphError> {
        let mut hit: HashSet<String> = HashSet::new();
        let mut stack: Vec<String> = changed.iter().map(|s| s.to_string()).collect();
        while let Some(path) = stack.pop() {
            if !hit.insert(path.clone()) { continue; }
            if let Some(deps) = self.dependents.get(&path) {
                stack.extend(deps.iter().cloned());
            }
        }
        Ok(self.cook_order()?.into_iter().filter(|p| hit.contains(p)).collect())
    }

    /// Compare new hashes against registered ones; returns paths whose
    /// content changed (or are new), then updates stored hashes.
    pub fn scan_changes(&mut self, current: &HashMap<String, u64>) -> Vec<String> {
        let mut changed = Vec::new();
        for (path, &hash) in current {
            match self.assets.get_mut(path) {
                Some(asset) if asset.hash != hash => {
                    asset.hash = hash;
                    changed.push(path.clone());
                }
                None => changed.push(path.clone()),
                _ => {}
            }
        }
        changed.sort();
        changed
    }
}
