use std::collections::BTreeMap;

use crate::error::{Error, Result};
use crate::permission::Permission;

/// A host function callable from mod bytecode. It receives plain `i64`
/// arguments and returns one `i64`. Host functions are trusted Rust
/// code: the whitelist is the security boundary, so a registered
/// function must validate its arguments and must not hand the mod raw
/// filesystem/network/process access.
pub type HostFn = Box<dyn Fn(&[i64]) -> std::result::Result<i64, String>>;

pub struct HostEntry {
    pub arity: usize,
    /// Permission the mod must have declared to call this function,
    /// or `None` for an always-available function.
    pub permission: Option<Permission>,
    pub func: HostFn,
}

/// The host API whitelist. A mod can call *only* names registered
/// here; anything else is rejected before the program runs
/// (`Vm::validate`) and again at the call site.
#[derive(Default)]
pub struct HostRegistry {
    entries: BTreeMap<String, HostEntry>,
}

impl HostRegistry {
    pub fn new() -> HostRegistry {
        HostRegistry::default()
    }

    pub fn register<F>(
        &mut self,
        name: &str,
        arity: usize,
        permission: Option<Permission>,
        func: F,
    ) -> Result<()>
    where
        F: Fn(&[i64]) -> std::result::Result<i64, String> + 'static,
    {
        if !is_valid_host_name(name) {
            return Err(Error::InvalidProgram(format!(
                "invalid host function name '{name}' (use [a-z][a-z0-9_]*)"
            )));
        }
        if self.entries.contains_key(name) {
            return Err(Error::DuplicateHost(name.to_string()));
        }
        self.entries.insert(
            name.to_string(),
            HostEntry {
                arity,
                permission,
                func: Box::new(func),
            },
        );
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&HostEntry> {
        self.entries.get(name)
    }

    pub fn contains(&self, name: &str) -> bool {
        self.entries.contains_key(name)
    }

    pub fn names(&self) -> Vec<&str> {
        self.entries.keys().map(|s| s.as_str()).collect()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

pub fn is_valid_host_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_lowercase() => {}
        _ => return false,
    }
    name.len() <= 64 && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}
