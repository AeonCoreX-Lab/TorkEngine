//! Action remapping with conflict detection.
//!
//! Many physical inputs may drive one action (Space *and* gamepad
//! South both jump). One physical input driving two actions is a
//! conflict: usually a mistake in a remap screen, occasionally
//! intentional (shared "confirm/back" contexts). The
//! [`ConflictPolicy`] decides: reject the new binding, steal the
//! input from the old action, or allow sharing explicitly.

use crate::buffer::ActionId;
use std::collections::BTreeMap;

/// A physical input. Codes are opaque to this crate — the platform
/// layer maps Godot key/button constants onto them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum InputCode {
    Key(u32),
    MouseButton(u8),
    GamepadButton(u8),
    /// Axis index plus direction sign (+1 / -1); sign is normalised
    /// to its signum on construction via [`InputCode::axis`].
    GamepadAxis(u8, i8),
    TouchZone(u8),
}

impl InputCode {
    /// Axis input with the direction normalised to +1 or -1
    /// (0 becomes +1).
    pub fn axis(index: u8, direction: i8) -> InputCode {
        InputCode::GamepadAxis(index, if direction < 0 { -1 } else { 1 })
    }
}

/// What to do when a binding would put one input on two actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictPolicy {
    /// Refuse the new binding; report the conflict.
    Reject,
    /// Remove the input from the old action, bind to the new one.
    Steal,
    /// Keep both bindings (shared input).
    AllowShared,
}

/// One input bound to more than one action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    pub input: InputCode,
    pub actions: Vec<ActionId>,
}

/// Why a bind was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BindError {
    /// Input already drives other action(s) under `Reject` policy.
    Conflict(Conflict),
}

impl std::fmt::Display for BindError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BindError::Conflict(c) => write!(
                f,
                "input {:?} already bound to {:?}",
                c.input, c.actions
            ),
        }
    }
}

impl std::error::Error for BindError {}

/// Action <-> input binding table. Iteration order is sorted by
/// input then action, so serialised bindings diff cleanly.
#[derive(Debug, Clone, Default)]
pub struct BindingMap {
    /// input -> actions (usually one).
    by_input: BTreeMap<InputCode, Vec<ActionId>>,
}

impl BindingMap {
    pub fn new() -> BindingMap {
        BindingMap::default()
    }

    /// Bind `input` to `action` under `policy`. Binding an already
    /// bound (input, action) pair is a no-op success.
    pub fn bind(
        &mut self,
        action: ActionId,
        input: InputCode,
        policy: ConflictPolicy,
    ) -> Result<(), BindError> {
        let existing = self.by_input.get(&input).cloned().unwrap_or_default();
        if existing.contains(&action) {
            return Ok(());
        }
        if !existing.is_empty() {
            match policy {
                ConflictPolicy::Reject => {
                    return Err(BindError::Conflict(Conflict {
                        input,
                        actions: existing,
                    }));
                }
                ConflictPolicy::Steal => {
                    self.by_input.insert(input, vec![action]);
                    return Ok(());
                }
                ConflictPolicy::AllowShared => {}
            }
        }
        self.by_input.entry(input).or_default().push(action);
        Ok(())
    }

    /// Remove one (action, input) binding. Returns true if it
    /// existed.
    pub fn unbind(&mut self, action: ActionId, input: InputCode) -> bool {
        if let Some(actions) = self.by_input.get_mut(&input) {
            let before = actions.len();
            actions.retain(|&a| a != action);
            let removed = actions.len() != before;
            if actions.is_empty() {
                self.by_input.remove(&input);
            }
            removed
        } else {
            false
        }
    }

    /// Remove every binding for `action`; returns how many inputs
    /// were unbound.
    pub fn unbind_action(&mut self, action: ActionId) -> usize {
        let inputs: Vec<InputCode> = self
            .by_input
            .iter()
            .filter(|(_, actions)| actions.contains(&action))
            .map(|(&input, _)| input)
            .collect();
        let n = inputs.len();
        for input in inputs {
            self.unbind(action, input);
        }
        n
    }

    /// Actions driven by `input` (empty if unbound).
    pub fn actions_for(&self, input: InputCode) -> &[ActionId] {
        self.by_input.get(&input).map_or(&[], |v| v.as_slice())
    }

    /// Inputs bound to `action`, sorted.
    pub fn inputs_for(&self, action: ActionId) -> Vec<InputCode> {
        self.by_input
            .iter()
            .filter(|(_, actions)| actions.contains(&action))
            .map(|(&input, _)| input)
            .collect()
    }

    /// Every input currently driving more than one action.
    pub fn conflicts(&self) -> Vec<Conflict> {
        self.by_input
            .iter()
            .filter(|(_, actions)| actions.len() > 1)
            .map(|(&input, actions)| Conflict {
                input,
                actions: actions.clone(),
            })
            .collect()
    }

    pub fn is_bound(&self, action: ActionId, input: InputCode) -> bool {
        self.actions_for(input).contains(&action)
    }

    /// Total (input, action) pairs.
    pub fn binding_count(&self) -> usize {
        self.by_input.values().map(|v| v.len()).sum()
    }

    /// All bindings as `(input, action)` pairs, sorted — the shape
    /// a settings file serialises.
    pub fn bindings(&self) -> Vec<(InputCode, ActionId)> {
        let mut out = Vec::with_capacity(self.binding_count());
        for (&input, actions) in &self.by_input {
            for &action in actions {
                out.push((input, action));
            }
        }
        out
    }

    /// Replace the whole table with `defaults` (reset-to-defaults
    /// in a remap screen). Defaults are applied with sharing
    /// allowed, since a shipped default set is authoritative.
    pub fn reset_to(&mut self, defaults: &[(ActionId, InputCode)]) {
        self.by_input.clear();
        for &(action, input) in defaults {
            let _ = self.bind(action, input, ConflictPolicy::AllowShared);
        }
    }
}
