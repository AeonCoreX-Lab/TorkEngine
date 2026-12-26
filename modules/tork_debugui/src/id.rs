//! Widget identity: an ID stack plus label parsing, in the immediate-mode
//! tradition. The same label in the same stack scope yields the same ID
//! every frame, which is how persistent state (window position, tree
//! open/closed, active drag) is keyed without retained widget objects.
//!
//! Label conventions (own implementation of the well-known scheme):
//! - `"Save"` — display text and ID source are both `Save`.
//! - `"Save##toolbar"` — display `Save`, ID source is the whole label, so
//!   two `Save` buttons in one scope can be told apart.
//! - `"Save###save_btn"` — display `Save`, ID source is `save_btn` only,
//!   so the ID survives display-text changes (e.g. localisation).

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id(pub u64);

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// FNV-1a over `bytes`, seeded so nested scopes hash differently.
pub fn hash_bytes(seed: u64, bytes: &[u8]) -> u64 {
    let mut h = seed ^ FNV_OFFSET;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(FNV_PRIME);
    }
    // Avoid 0 so Id(0) can mean "none" for callers that want it.
    if h == 0 {
        1
    } else {
        h
    }
}

/// Split a label into (display text, ID source).
pub fn parse_label(label: &str) -> (&str, &str) {
    if let Some(idx) = label.find("###") {
        (&label[..idx], &label[idx + 3..])
    } else if let Some(idx) = label.find("##") {
        (&label[..idx], label)
    } else {
        (label, label)
    }
}

#[derive(Clone, Debug, Default)]
pub struct IdStack {
    stack: Vec<Id>,
}

impl IdStack {
    pub fn new() -> Self {
        IdStack { stack: Vec::new() }
    }
    fn seed(&self) -> u64 {
        self.stack.last().map(|id| id.0).unwrap_or(0)
    }
    /// ID for `label` in the current scope (does not push).
    pub fn make_id(&self, label: &str) -> Id {
        let (_, source) = parse_label(label);
        Id(hash_bytes(self.seed(), source.as_bytes()))
    }
    /// ID for an integer key (entity id, row index, ...) in this scope.
    pub fn make_id_int(&self, value: u64) -> Id {
        Id(hash_bytes(self.seed(), &value.to_le_bytes()))
    }
    pub fn push(&mut self, label: &str) -> Id {
        let id = self.make_id(label);
        self.stack.push(id);
        id
    }
    pub fn push_int(&mut self, value: u64) -> Id {
        let id = self.make_id_int(value);
        self.stack.push(id);
        id
    }
    pub fn pop(&mut self) -> Option<Id> {
        self.stack.pop()
    }
    pub fn depth(&self) -> usize {
        self.stack.len()
    }
    pub fn clear(&mut self) {
        self.stack.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_parsing() {
        assert_eq!(parse_label("Save"), ("Save", "Save"));
        assert_eq!(parse_label("Save##toolbar"), ("Save", "Save##toolbar"));
        assert_eq!(parse_label("Save###save_btn"), ("Save", "save_btn"));
        assert_eq!(parse_label("###only_id"), ("", "only_id"));
    }

    #[test]
    fn same_label_same_id_different_scope_different_id() {
        let mut stack = IdStack::new();
        let a = stack.make_id("OK");
        assert_eq!(a, stack.make_id("OK"));
        assert_ne!(a, stack.make_id("Cancel"));
        stack.push("window_a");
        let in_a = stack.make_id("OK");
        stack.pop();
        stack.push("window_b");
        let in_b = stack.make_id("OK");
        assert_ne!(in_a, in_b);
        assert_ne!(in_a, a);
    }

    #[test]
    fn hash_suffix_disambiguates_and_triple_hash_is_stable() {
        let stack = IdStack::new();
        assert_ne!(stack.make_id("Save##a"), stack.make_id("Save##b"));
        // Display text may change; ### id stays.
        assert_eq!(stack.make_id("Save###s"), stack.make_id("Store###s"));
    }
}
