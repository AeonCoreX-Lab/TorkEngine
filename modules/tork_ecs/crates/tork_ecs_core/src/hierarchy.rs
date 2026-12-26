//! Entity hierarchy (Bevy relationships-inspired): parent/children
//! links kept outside archetypes so reparenting never moves rows.
//! Cycle-safe, recursive despawn support, depth-first traversal.

use crate::storage::Entity;
use crate::World;
use std::collections::HashMap;

#[derive(Default)]
pub struct Hierarchy {
    parent: HashMap<Entity, Entity>,
    children: HashMap<Entity, Vec<Entity>>,
}

impl Hierarchy {
    pub fn new() -> Self { Self::default() }

    /// Link child under parent. Returns false on cycle or self-link.
    pub fn set_parent(&mut self, child: Entity, parent: Entity) -> bool {
        if child == parent { return false; }
        // Cycle check: parent must not be a descendant of child.
        let mut cursor = Some(parent);
        while let Some(e) = cursor {
            if e == child { return false; }
            cursor = self.parent.get(&e).copied();
        }
        self.remove_parent(child);
        self.parent.insert(child, parent);
        self.children.entry(parent).or_default().push(child);
        true
    }

    pub fn remove_parent(&mut self, child: Entity) -> Option<Entity> {
        let parent = self.parent.remove(&child)?;
        if let Some(list) = self.children.get_mut(&parent) {
            list.retain(|&c| c != child);
        }
        Some(parent)
    }

    pub fn parent_of(&self, child: Entity) -> Option<Entity> {
        self.parent.get(&child).copied()
    }
    pub fn children_of(&self, parent: Entity) -> &[Entity] {
        self.children.get(&parent).map(Vec::as_slice).unwrap_or(&[])
    }
    pub fn roots(&self, all: &[Entity]) -> Vec<Entity> {
        all.iter().copied().filter(|e| !self.parent.contains_key(e)).collect()
    }

    /// Depth-first descendants (excluding the entity itself).
    pub fn descendants(&self, root: Entity) -> Vec<Entity> {
        let mut out = Vec::new();
        let mut stack: Vec<Entity> = self.children_of(root).to_vec();
        stack.reverse();
        while let Some(e) = stack.pop() {
            out.push(e);
            let mut kids = self.children_of(e).to_vec();
            kids.reverse();
            stack.extend(kids);
        }
        out
    }

    /// Forget an entity and detach its children (they become roots).
    pub fn forget(&mut self, entity: Entity) {
        self.remove_parent(entity);
        if let Some(kids) = self.children.remove(&entity) {
            for kid in kids {
                self.parent.remove(&kid);
            }
        }
    }
}

impl World {
    /// Despawn an entity and all its hierarchy descendants.
    pub fn despawn_recursive(&mut self, root: Entity) -> usize {
        let mut targets = self.hierarchy.descendants(root);
        targets.push(root);
        let mut count = 0;
        for entity in targets {
            self.hierarchy.forget(entity);
            if self.despawn(entity) { count += 1; }
        }
        count
    }
}
