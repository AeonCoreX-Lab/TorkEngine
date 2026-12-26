//! Cloneable VM state. Keeping every piece of execution state in one
//! cloneable struct is what makes line look-ahead (checkpoint/rollback in
//! `Story::continue_line`) and save/load straightforward.

use crate::value::Value;
use std::collections::{HashMap, HashSet};

/// Position inside the container tree: absolute container path + index of
/// the next content node to execute.
#[derive(Clone, Debug, PartialEq)]
pub struct Pointer {
    pub container: Vec<String>,
    pub index: usize,
}

impl Pointer {
    pub fn root() -> Pointer {
        Pointer {
            container: Vec::new(),
            index: 0,
        }
    }

    pub fn container_key(&self) -> String {
        self.container.join(".")
    }
}

/// One tunnel/function call frame.
#[derive(Clone, Debug, Default)]
pub struct Frame {
    pub return_pointer: Option<Pointer>,
    pub temps: HashMap<String, Value>,
}

/// A choice collected during execution, waiting to be presented.
#[derive(Clone, Debug)]
pub struct PendingChoice {
    pub text: String,
    /// Absolute target container path.
    pub target: Vec<String>,
    pub once_only: bool,
    pub invisible_default: bool,
}

#[derive(Clone, Debug)]
pub struct VmState {
    pub pointer: Option<Pointer>,
    pub eval_stack: Vec<Value>,
    /// Output buffers: index 0 is the current line, deeper entries are
    /// string captures (`str` ... `/str`).
    pub output: Vec<String>,
    pub variables: HashMap<String, Value>,
    pub global_temps: HashMap<String, Value>,
    pub call_stack: Vec<Frame>,
    pub pending_choices: Vec<PendingChoice>,
    /// Targets of once-only choices already taken (dotted paths).
    pub chosen_once: HashSet<String>,
    /// Visit counts by dotted container path ("" is the root).
    pub visits: HashMap<String, i64>,
    /// Turn index at which each container was last visited.
    pub visit_turns: HashMap<String, i64>,
    pub turn_index: i64,
    pub rng_state: u64,
    pub current_tags: Vec<String>,
    pub ended: bool,
    /// Set by glue: strip leading whitespace from the next text output.
    pub suppress_leading_ws: bool,
}

impl Default for VmState {
    fn default() -> Self {
        VmState {
            pointer: Some(Pointer::root()),
            eval_stack: Vec::new(),
            output: vec![String::new()],
            variables: HashMap::new(),
            global_temps: HashMap::new(),
            call_stack: Vec::new(),
            pending_choices: Vec::new(),
            chosen_once: HashSet::new(),
            visits: HashMap::new(),
            visit_turns: HashMap::new(),
            turn_index: 0,
            // Fixed default seed: deterministic until the story calls srnd.
            rng_state: 0x2545_F491_4F6C_DD1D,
            current_tags: Vec::new(),
            ended: false,
            suppress_leading_ws: false,
        }
    }
}

impl VmState {
    pub fn visible_choices(&self) -> Vec<&PendingChoice> {
        self.pending_choices
            .iter()
            .filter(|c| !c.invisible_default)
            .collect()
    }

    pub fn has_visible_choices(&self) -> bool {
        self.pending_choices.iter().any(|c| !c.invisible_default)
    }

    /// xorshift64* — small deterministic PRNG for Ink's `rnd`.
    pub fn next_random(&mut self, min: i64, max: i64) -> i64 {
        let mut x = self.rng_state;
        if x == 0 {
            x = 0x2545_F491_4F6C_DD1D;
        }
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng_state = x;
        let value = x.wrapping_mul(0x2545_F491_4F6C_DD1D);
        if max <= min {
            return min;
        }
        let span = (max - min + 1) as u64;
        min + (value % span) as i64
    }

    pub fn record_visit(&mut self, container: &[String]) {
        let key = container.join(".");
        *self.visits.entry(key.clone()).or_insert(0) += 1;
        self.visit_turns.insert(key, self.turn_index);
    }

    pub fn visit_count(&self, container: &[String]) -> i64 {
        self.visits.get(&container.join(".")).copied().unwrap_or(0)
    }
}
