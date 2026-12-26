//! A named collection of typed parameters with dirty tracking.
//!
//! Every effective change bumps the collection's generation counter and
//! records the parameter in the dirty list. Renderers poll
//! [`ParameterCollection::take_dirty`] (change listeners, polling
//! style) or compare generations before re-packing/re-uploading a
//! uniform buffer — no callbacks into user code, no re-entrancy.

use crate::animation::{Easing, Preset, Transition};
use crate::error::{MaterialError, Result};
use crate::pack::{pack_parameters, PackedBuffer};
use crate::value::ParamValue;
use std::collections::HashMap;

struct Parameter {
    name: String,
    value: ParamValue,
    default: ParamValue,
}

/// One dirty-parameter notification, drained by polling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirtyEvent {
    pub collection: String,
    pub parameter: String,
    /// Collection generation at which the change happened.
    pub generation: u64,
}

/// An immutable copy of a collection's values at one generation.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub collection: String,
    pub generation: u64,
    pub values: Vec<(String, ParamValue)>,
}

impl Snapshot {
    pub fn get(&self, name: &str) -> Option<ParamValue> {
        self.values.iter().find(|(n, _)| n == name).map(|(_, v)| *v)
    }
    pub fn pack(&self) -> PackedBuffer {
        pack_parameters(&self.values, self.generation)
    }
}

/// A named set of global material parameters (e.g. `"weather"`,
/// `"time_of_day"`, `"post_process"`).
pub struct ParameterCollection {
    name: String,
    params: Vec<Parameter>,
    index: HashMap<String, usize>,
    generation: u64,
    dirty: Vec<DirtyEvent>,
    transition: Option<Transition>,
}

impl ParameterCollection {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            params: Vec::new(),
            index: HashMap::new(),
            generation: 0,
            dirty: Vec::new(),
            transition: None,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }
    /// Bumps once per effective change (setting the same value is not a
    /// change). Starts at 0; defining parameters does not bump it.
    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn len(&self) -> usize {
        self.params.len()
    }
    pub fn is_empty(&self) -> bool {
        self.params.is_empty()
    }
    pub fn parameter_names(&self) -> Vec<&str> {
        self.params.iter().map(|p| p.name.as_str()).collect()
    }
    pub fn contains(&self, name: &str) -> bool {
        self.index.contains_key(name)
    }

    /// Define a parameter with its default (and initial) value. The
    /// type is fixed by the default for the parameter's lifetime.
    /// Definition order is the uniform-buffer layout order.
    pub fn define(&mut self, name: &str, default: ParamValue) -> Result<()> {
        if self.index.contains_key(name) {
            return Err(MaterialError::DuplicateParameter {
                collection: self.name.clone(),
                parameter: name.to_string(),
            });
        }
        if !default.is_finite() {
            return Err(MaterialError::InvalidValue(format!(
                "default for '{name}' is not finite"
            )));
        }
        self.index.insert(name.to_string(), self.params.len());
        self.params.push(Parameter {
            name: name.to_string(),
            value: default,
            default,
        });
        Ok(())
    }

    fn lookup(&self, name: &str) -> Result<&Parameter> {
        self.index
            .get(name)
            .map(|&i| &self.params[i])
            .ok_or_else(|| MaterialError::UnknownParameter {
                collection: self.name.clone(),
                parameter: name.to_string(),
            })
    }

    pub fn get(&self, name: &str) -> Result<ParamValue> {
        Ok(self.lookup(name)?.value)
    }

    fn type_error(&self, name: &str, expected: &'static str, actual: &'static str) -> MaterialError {
        MaterialError::TypeMismatch {
            collection: self.name.clone(),
            parameter: name.to_string(),
            expected,
            actual,
        }
    }

    pub fn get_float(&self, name: &str) -> Result<f32> {
        match self.get(name)? {
            ParamValue::Float(v) => Ok(v),
            other => Err(self.type_error(name, "float", other.type_name())),
        }
    }
    pub fn get_vec2(&self, name: &str) -> Result<[f32; 2]> {
        match self.get(name)? {
            ParamValue::Vec2(v) => Ok(v),
            other => Err(self.type_error(name, "vec2", other.type_name())),
        }
    }
    pub fn get_vec3(&self, name: &str) -> Result<[f32; 3]> {
        match self.get(name)? {
            ParamValue::Vec3(v) => Ok(v),
            other => Err(self.type_error(name, "vec3", other.type_name())),
        }
    }
    pub fn get_vec4(&self, name: &str) -> Result<[f32; 4]> {
        match self.get(name)? {
            ParamValue::Vec4(v) => Ok(v),
            other => Err(self.type_error(name, "vec4", other.type_name())),
        }
    }
    pub fn get_colour(&self, name: &str) -> Result<[f32; 4]> {
        match self.get(name)? {
            ParamValue::Colour(v) => Ok(v),
            other => Err(self.type_error(name, "colour", other.type_name())),
        }
    }
    pub fn get_bool(&self, name: &str) -> Result<bool> {
        match self.get(name)? {
            ParamValue::Bool(v) => Ok(v),
            other => Err(self.type_error(name, "bool", other.type_name())),
        }
    }
    pub fn get_int(&self, name: &str) -> Result<i32> {
        match self.get(name)? {
            ParamValue::Int(v) => Ok(v),
            other => Err(self.type_error(name, "int", other.type_name())),
        }
    }

    /// Set a parameter. Type must match the definition exactly
    /// (colour ≠ vec4). Returns `true` if the value actually changed
    /// (and generation/dirty were updated). A manual set of a parameter
    /// being driven by a transition removes it from that transition —
    /// the manual value wins.
    pub fn set(&mut self, name: &str, value: ParamValue) -> Result<bool> {
        let current = self.lookup(name)?.value;
        if !current.same_type(&value) {
            return Err(self.type_error(name, current.type_name(), value.type_name()));
        }
        if !value.is_finite() {
            return Err(MaterialError::InvalidValue(format!(
                "value for '{name}' is not finite"
            )));
        }
        if let Some(t) = &mut self.transition {
            t.from.retain(|(n, _)| n != name);
            t.to.retain(|(n, _)| n != name);
            if t.to.is_empty() {
                self.transition = None;
            }
        }
        Ok(self.set_inner(name, value))
    }

    pub fn set_float(&mut self, name: &str, v: f32) -> Result<bool> {
        self.set(name, ParamValue::Float(v))
    }
    pub fn set_colour(&mut self, name: &str, v: [f32; 4]) -> Result<bool> {
        self.set(name, ParamValue::Colour(v))
    }
    pub fn set_bool(&mut self, name: &str, v: bool) -> Result<bool> {
        self.set(name, ParamValue::Bool(v))
    }
    pub fn set_int(&mut self, name: &str, v: i32) -> Result<bool> {
        self.set(name, ParamValue::Int(v))
    }

    fn set_inner(&mut self, name: &str, value: ParamValue) -> bool {
        let idx = self.index[name];
        if self.params[idx].value == value {
            return false;
        }
        self.params[idx].value = value;
        self.generation += 1;
        // Coalesce: one dirty event per parameter, latest generation.
        if let Some(event) = self.dirty.iter_mut().find(|e| e.parameter == name) {
            event.generation = self.generation;
        } else {
            self.dirty.push(DirtyEvent {
                collection: self.name.clone(),
                parameter: name.to_string(),
                generation: self.generation,
            });
        }
        true
    }

    /// Restore one parameter to its defined default.
    pub fn reset(&mut self, name: &str) -> Result<bool> {
        let default = self.lookup(name)?.default;
        self.set(name, default)
    }

    /// Restore every parameter to its default; returns how many changed.
    pub fn reset_all(&mut self) -> usize {
        self.transition = None;
        let defaults: Vec<(String, ParamValue)> =
            self.params.iter().map(|p| (p.name.clone(), p.default)).collect();
        defaults
            .iter()
            .filter(|(n, v)| self.set_inner(n, *v))
            .count()
    }

    pub fn is_dirty(&self) -> bool {
        !self.dirty.is_empty()
    }
    /// Dirty parameters since the last `take_dirty`, without clearing.
    pub fn dirty_parameters(&self) -> Vec<&str> {
        self.dirty.iter().map(|e| e.parameter.as_str()).collect()
    }
    /// Drain dirty events (polling change listeners). Generation is
    /// unaffected — it is the monotonic version, not a dirty flag.
    pub fn take_dirty(&mut self) -> Vec<DirtyEvent> {
        std::mem::take(&mut self.dirty)
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            collection: self.name.clone(),
            generation: self.generation,
            values: self.params.iter().map(|p| (p.name.clone(), p.value)).collect(),
        }
    }

    /// Pack current values into a std140-style uniform block.
    pub fn pack(&self) -> PackedBuffer {
        self.snapshot().pack()
    }

    // --- transitions -------------------------------------------------

    /// Start interpolating towards a preset's values over
    /// `duration_secs`. Every named parameter must exist with a
    /// matching type; on any error nothing changes. A duration of 0
    /// applies the preset immediately. Starting a new transition
    /// retargets from current values.
    pub fn start_transition(
        &mut self,
        preset: &Preset,
        duration_secs: f32,
        easing: Easing,
    ) -> Result<()> {
        if !duration_secs.is_finite() || duration_secs < 0.0 {
            return Err(MaterialError::InvalidValue(
                "transition duration must be finite and non-negative".into(),
            ));
        }
        // Validate everything before touching anything.
        let mut from = Vec::with_capacity(preset.values.len());
        for (name, target) in &preset.values {
            let current = self.lookup(name)?.value;
            if !current.same_type(target) {
                return Err(self.type_error(name, current.type_name(), target.type_name()));
            }
            if !target.is_finite() {
                return Err(MaterialError::InvalidValue(format!(
                    "preset value for '{name}' is not finite"
                )));
            }
            from.push((name.clone(), current));
        }
        if duration_secs == 0.0 {
            self.transition = None;
            for (name, target) in &preset.values {
                self.set_inner(name, *target);
            }
            return Ok(());
        }
        self.transition = Some(Transition {
            from,
            to: preset.values.clone(),
            duration_secs,
            elapsed_secs: 0.0,
            easing,
        });
        Ok(())
    }

    pub fn is_transitioning(&self) -> bool {
        self.transition.is_some()
    }
    pub fn transition_progress(&self) -> Option<f32> {
        self.transition.as_ref().map(|t| t.progress())
    }
    pub fn cancel_transition(&mut self) {
        self.transition = None;
    }

    /// Advance the active transition by `dt_secs`, applying
    /// interpolated values (dirty/generation update as usual).
    /// Returns `true` if a transition finished during this call.
    pub fn update(&mut self, dt_secs: f32) -> bool {
        let Some(mut t) = self.transition.take() else {
            return false;
        };
        t.elapsed_secs += dt_secs.max(0.0);
        let eased = t.eased_progress();
        let finished = t.is_finished();
        for ((name, from), (_, to)) in t.from.iter().zip(t.to.iter()) {
            let value = if finished { *to } else { from.lerp(to, eased) };
            self.set_inner(name, value);
        }
        if finished {
            true
        } else {
            self.transition = Some(t);
            false
        }
    }
}
