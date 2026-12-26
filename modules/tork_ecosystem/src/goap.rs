//! Simple GOAP planner: A* over boolean world-state facts.
//!
//! Facts are bits in a `u64` mask (up to 64 facts). An action has
//! preconditions (mask + required values), effects (mask + values
//! written) and a positive cost. The planner returns the cheapest
//! action sequence reaching the goal, or `None`.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct State(pub u64);

impl State {
    pub fn new() -> Self {
        State(0)
    }
    pub fn set(&mut self, fact: u32, value: bool) {
        if fact >= 64 {
            return;
        }
        if value {
            self.0 |= 1u64 << fact;
        } else {
            self.0 &= !(1u64 << fact);
        }
    }
    pub fn get(&self, fact: u32) -> bool {
        fact < 64 && (self.0 >> fact) & 1 == 1
    }
    /// True when every fact in `mask` equals the bit in `values`.
    pub fn matches(&self, mask: u64, values: u64) -> bool {
        self.0 & mask == values & mask
    }
    pub fn apply(&self, mask: u64, values: u64) -> State {
        State((self.0 & !mask) | (values & mask))
    }
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Debug)]
pub struct Action {
    pub name: &'static str,
    pub pre_mask: u64,
    pub pre_values: u64,
    pub eff_mask: u64,
    pub eff_values: u64,
    pub cost: f32,
}

impl Action {
    pub fn new(name: &'static str, cost: f32) -> Self {
        Self {
            name,
            pre_mask: 0,
            pre_values: 0,
            eff_mask: 0,
            eff_values: 0,
            cost: cost.max(0.001),
        }
    }
    pub fn requires(mut self, fact: u32, value: bool) -> Self {
        if fact < 64 {
            self.pre_mask |= 1u64 << fact;
            if value {
                self.pre_values |= 1u64 << fact;
            } else {
                self.pre_values &= !(1u64 << fact);
            }
        }
        self
    }
    pub fn sets(mut self, fact: u32, value: bool) -> Self {
        if fact < 64 {
            self.eff_mask |= 1u64 << fact;
            if value {
                self.eff_values |= 1u64 << fact;
            } else {
                self.eff_values &= !(1u64 << fact);
            }
        }
        self
    }
    pub fn applicable(&self, s: State) -> bool {
        s.matches(self.pre_mask, self.pre_values)
    }
    pub fn apply(&self, s: State) -> State {
        s.apply(self.eff_mask, self.eff_values)
    }
}

#[derive(Clone, Debug)]
pub struct Plan {
    /// Indices into the action slice, in execution order.
    pub actions: Vec<usize>,
    pub total_cost: f32,
}

struct Node {
    state: State,
    g: f32,
    parent: Option<usize>,
    action: Option<usize>,
}

/// A* search. Heuristic: number of unsatisfied goal facts times the
/// cheapest action cost (admissible when every action fixes at most
/// ... it can fix several, so we divide by the max goal-facts any
/// single action can satisfy to stay admissible).
pub fn plan(start: State, goal_mask: u64, goal_values: u64, actions: &[Action], max_nodes: usize) -> Option<Plan> {
    if start.matches(goal_mask, goal_values) {
        return Some(Plan { actions: Vec::new(), total_cost: 0.0 });
    }
    let min_cost = actions.iter().map(|a| a.cost).fold(f32::INFINITY, f32::min);
    if !min_cost.is_finite() {
        return None;
    }
    let max_fix = actions
        .iter()
        .map(|a| (a.eff_mask & goal_mask).count_ones())
        .max()
        .unwrap_or(1)
        .max(1) as f32;
    let heuristic = |s: State| -> f32 {
        let wrong = ((s.0 ^ goal_values) & goal_mask).count_ones() as f32;
        wrong / max_fix * min_cost
    };

    let mut nodes: Vec<Node> = vec![Node { state: start, g: 0.0, parent: None, action: None }];
    // Open list as (f, node index); small worlds, linear min is fine
    // and keeps the code dependency-free and deterministic.
    let mut open: Vec<usize> = vec![0];
    let mut best_g: std::collections::HashMap<u64, f32> = std::collections::HashMap::new();
    best_g.insert(start.0, 0.0);

    while !open.is_empty() {
        // Pick lowest f; tie-break lowest index for determinism.
        let mut pick = 0usize;
        let mut pick_f = f32::INFINITY;
        for (pos, &idx) in open.iter().enumerate() {
            let f = nodes[idx].g + heuristic(nodes[idx].state);
            if f < pick_f - f32::EPSILON {
                pick_f = f;
                pick = pos;
            }
        }
        let cur = open.remove(pick);
        let cur_state = nodes[cur].state;
        let cur_g = nodes[cur].g;
        if cur_state.matches(goal_mask, goal_values) {
            let mut seq = Vec::new();
            let mut at = cur;
            while let Some(a) = nodes[at].action {
                seq.push(a);
                at = nodes[at].parent.unwrap();
            }
            seq.reverse();
            return Some(Plan { actions: seq, total_cost: cur_g });
        }
        if nodes.len() >= max_nodes.max(1) {
            return None;
        }
        for (ai, action) in actions.iter().enumerate() {
            if !action.applicable(cur_state) {
                continue;
            }
            let next = action.apply(cur_state);
            if next == cur_state {
                continue;
            }
            let g = cur_g + action.cost;
            if let Some(&known) = best_g.get(&next.0) {
                if g >= known {
                    continue;
                }
            }
            best_g.insert(next.0, g);
            nodes.push(Node { state: next, g, parent: Some(cur), action: Some(ai) });
            open.push(nodes.len() - 1);
        }
    }
    None
}
