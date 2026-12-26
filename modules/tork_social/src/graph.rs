//! NPC relationship graph: directed affinity edges in
//! [-100, 100] (A may adore B while B barely tolerates A).
//! Queries: friends/rivals of an NPC, mutual friends, strongest
//! bond, and shortest introduction path through friendly edges
//! ("who can introduce me to the sect elder?").

use std::collections::{HashMap, HashSet, VecDeque};

pub const FRIEND_THRESHOLD: f32 = 30.0;
pub const RIVAL_THRESHOLD: f32 = -30.0;

#[derive(Debug, Clone, Default)]
pub struct RelationshipGraph {
    /// (from, to) -> affinity.
    edges: HashMap<(u64, u64), f32>,
    nodes: HashSet<u64>,
}

impl RelationshipGraph {
    pub fn new() -> Self {
        RelationshipGraph::default()
    }

    pub fn add_npc(&mut self, id: u64) {
        self.nodes.insert(id);
    }

    pub fn npc_count(&self) -> usize {
        self.nodes.len()
    }

    /// Set A's affinity toward B (clamped). Self-edges ignored.
    pub fn set_affinity(&mut self, from: u64, to: u64, affinity: f32) {
        if from == to {
            return;
        }
        self.nodes.insert(from);
        self.nodes.insert(to);
        self.edges.insert((from, to), affinity.clamp(-100.0, 100.0));
    }

    /// Set both directions at once (mutual bond).
    pub fn set_mutual(&mut self, a: u64, b: u64, affinity: f32) {
        self.set_affinity(a, b, affinity);
        self.set_affinity(b, a, affinity);
    }

    /// Adjust A's affinity toward B by a delta (gift, insult...).
    pub fn adjust(&mut self, from: u64, to: u64, delta: f32) -> f32 {
        let next = self.affinity(from, to) + delta;
        self.set_affinity(from, to, next);
        self.affinity(from, to)
    }

    pub fn affinity(&self, from: u64, to: u64) -> f32 {
        self.edges.get(&(from, to)).copied().unwrap_or(0.0)
    }

    /// NPCs `id` considers friends, strongest first.
    pub fn friends_of(&self, id: u64) -> Vec<(u64, f32)> {
        self.neighbours(id, |a| a >= FRIEND_THRESHOLD)
    }

    /// NPCs `id` considers rivals/enemies, most hostile first.
    pub fn rivals_of(&self, id: u64) -> Vec<(u64, f32)> {
        let mut rivals = self.neighbours(id, |a| a <= RIVAL_THRESHOLD);
        rivals.reverse();
        rivals
    }

    fn neighbours(&self, id: u64, keep: impl Fn(f32) -> bool) -> Vec<(u64, f32)> {
        let mut out: Vec<(u64, f32)> = self
            .edges
            .iter()
            .filter(|((from, _), affinity)| *from == id && keep(**affinity))
            .map(|((_, to), affinity)| (*to, *affinity))
            .collect();
        out.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        out
    }

    /// NPCs both `a` and `b` consider friends.
    pub fn mutual_friends(&self, a: u64, b: u64) -> Vec<u64> {
        let a_friends: HashSet<u64> = self.friends_of(a).into_iter().map(|(id, _)| id).collect();
        let mut mutual: Vec<u64> = self
            .friends_of(b)
            .into_iter()
            .map(|(id, _)| id)
            .filter(|id| a_friends.contains(id))
            .collect();
        mutual.sort_unstable();
        mutual
    }

    /// The NPC `id` likes most, if any positive edge exists.
    pub fn strongest_bond(&self, id: u64) -> Option<(u64, f32)> {
        self.neighbours(id, |a| a > 0.0).into_iter().next()
    }

    /// Shortest path from `from` to `to` following friendly edges
    /// (affinity >= friend threshold), inclusive of both ends.
    /// None when unreachable. Direct friendship = [from, to].
    pub fn introduction_path(&self, from: u64, to: u64) -> Option<Vec<u64>> {
        if from == to {
            return Some(vec![from]);
        }
        let mut visited: HashSet<u64> = HashSet::from([from]);
        let mut parent: HashMap<u64, u64> = HashMap::new();
        let mut queue: VecDeque<u64> = VecDeque::from([from]);
        while let Some(current) = queue.pop_front() {
            for (next, _) in self.friends_of(current) {
                if visited.insert(next) {
                    parent.insert(next, current);
                    if next == to {
                        let mut path = vec![to];
                        let mut node = to;
                        while node != from {
                            node = parent[&node];
                            path.push(node);
                        }
                        path.reverse();
                        return Some(path);
                    }
                    queue.push_back(next);
                }
            }
        }
        None
    }
}
