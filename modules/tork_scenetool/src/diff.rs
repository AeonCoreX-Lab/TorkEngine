//! Structural scene diff by node path.
//!
//! Nodes are identified by path (`/Root/Player/Camera`). A rename
//! or reparent therefore reads as remove + add — there is no
//! stable node ID in the text format to track identity through a
//! rename, and pretending otherwise would guess. Property changes
//! are reported per key with old and new values; typed values mean
//! `health=100` vs `health=100.0` is a real change (int -> float)
//! while `1.0` vs `1.00` is not.

use crate::scene::{Scene, Value};
use std::collections::BTreeMap;

/// One property's change on a node present in both scenes.
/// `None` means the property was absent on that side.
#[derive(Debug, Clone, PartialEq)]
pub struct PropertyChange {
    pub key: String,
    pub old: Option<Value>,
    pub new: Option<Value>,
}

/// All property changes on one node.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeChange {
    pub path: String,
    pub properties: Vec<PropertyChange>,
}

/// Structural difference between two scenes. Path lists are sorted.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SceneDiff {
    /// Node paths present only in the new scene. Every node of an
    /// added subtree is listed (a new branch is fully visible).
    pub added: Vec<String>,
    /// Node paths present only in the old scene.
    pub removed: Vec<String>,
    /// Nodes present in both whose properties differ.
    pub changed: Vec<NodeChange>,
}

impl SceneDiff {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.changed.is_empty()
    }

    /// Total property changes across all changed nodes.
    pub fn property_change_count(&self) -> usize {
        self.changed.iter().map(|c| c.properties.len()).sum()
    }
}

/// Diff `old` against `new`.
pub fn diff_scenes(old: &Scene, new: &Scene) -> SceneDiff {
    let old_map: BTreeMap<String, &crate::scene::Node> = old.flatten().into_iter().collect();
    let new_map: BTreeMap<String, &crate::scene::Node> = new.flatten().into_iter().collect();
    let mut diff = SceneDiff::default();

    for path in new_map.keys() {
        if !old_map.contains_key(path) {
            diff.added.push(path.clone());
        }
    }
    for (path, old_node) in &old_map {
        match new_map.get(path) {
            None => diff.removed.push(path.clone()),
            Some(new_node) => {
                let mut properties = Vec::new();
                let keys: std::collections::BTreeSet<&String> = old_node
                    .properties
                    .keys()
                    .chain(new_node.properties.keys())
                    .collect();
                for key in keys {
                    let old_v = old_node.properties.get(key);
                    let new_v = new_node.properties.get(key);
                    if old_v != new_v {
                        properties.push(PropertyChange {
                            key: key.clone(),
                            old: old_v.cloned(),
                            new: new_v.cloned(),
                        });
                    }
                }
                if !properties.is_empty() {
                    diff.changed.push(NodeChange {
                        path: path.clone(),
                        properties,
                    });
                }
            }
        }
    }
    diff
}
