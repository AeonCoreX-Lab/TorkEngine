//! The Ink story VM: executes the container tree from [`crate::node`].
//!
//! Execution model, mirroring the reference Ink runtime at the level this
//! subset covers: a pointer walks content nodes; `ev`/`/ev` bracket
//! expression evaluation on a value stack; choice points collect pending
//! choices (popping condition/start/choice-only strings per their flags);
//! when execution reaches a divert/`done`/`end` with visible choices
//! pending it blocks and presents them; an invisible-default choice is
//! taken automatically when no visible choice remains. Diverts jump by
//! absolute (`knot.stitch`) or relative (`.^.^.g-0`) path; tunnels and
//! function calls push a return frame, `->->` pops it.

use crate::error::{NarrativeError, Result};
use crate::node::{parse_story, Container};
use crate::state::{PendingChoice, Pointer, VmState};
use crate::value::Value;
use std::collections::HashMap;
use std::rc::Rc;

/// A choice currently offered to the player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub index: usize,
    pub text: String,
}

type ExternalFn = Rc<dyn Fn(&[Value]) -> Value>;

pub struct Story {
    pub(crate) root: Container,
    ink_version: u64,
    list_defs: Vec<String>,
    pub(crate) state: VmState,
    pub(crate) externals: HashMap<String, ExternalFn>,
}

#[derive(PartialEq)]
pub(crate) enum RunMode {
    Line,
    Maximal,
}

pub(crate) enum Flow {
    Continue,
    /// Substantive output arrived after a completed line; caller rolls back.
    LineOverflow,
}

impl Story {
    /// Parse inklecate JSON and run the `global decl` container (variable
    /// declarations) if present, leaving the story at the root start.
    pub fn from_json(json: &str) -> Result<Story> {
        let file = parse_story(json)?;
        let mut story = Story {
            root: file.root,
            ink_version: file.ink_version,
            list_defs: file.list_defs,
            state: VmState::default(),
            externals: HashMap::new(),
        };
        if story.root.child("global decl").is_some() {
            story.state.pointer = Some(Pointer {
                container: vec!["global decl".to_string()],
                index: 0,
            });
            story.run(RunMode::Maximal)?;
            // Global decl ends with done/end; reset to story start.
            story.state.ended = false;
            story.state.pending_choices.clear();
            story.state.output = vec![String::new()];
            story.state.current_tags.clear();
            story.state.eval_stack.clear();
            story.state.pointer = Some(Pointer::root());
        }
        story.state.record_visit(&[]);
        Ok(story)
    }

    pub fn ink_version(&self) -> u64 {
        self.ink_version
    }

    /// Names of lists declared in `listDefs` (list values unsupported).
    pub fn list_defs(&self) -> &[String] {
        &self.list_defs
    }

    /// Register a Rust implementation for an Ink `EXTERNAL` function.
    pub fn bind_external<F>(&mut self, name: &str, function: F)
    where
        F: Fn(&[Value]) -> Value + 'static,
    {
        self.externals.insert(name.to_string(), Rc::new(function));
    }

    pub fn can_continue(&self) -> bool {
        !self.state.ended
            && self.state.pointer.is_some()
            && !self.state.has_visible_choices()
    }

    pub fn ended(&self) -> bool {
        self.state.ended
    }

    /// Choices currently offered (empty while `can_continue()`).
    pub fn current_choices(&self) -> Vec<Choice> {
        self.state
            .visible_choices()
            .iter()
            .enumerate()
            .map(|(index, choice)| Choice {
                index,
                text: choice.text.clone(),
            })
            .collect()
    }

    /// Tags attached to the most recently returned line.
    pub fn current_tags(&self) -> &[String] {
        &self.state.current_tags
    }

    pub fn get_variable(&self, name: &str) -> Option<&Value> {
        self.state.variables.get(name)
    }

    pub fn set_variable(&mut self, name: &str, value: Value) {
        self.state.variables.insert(name.to_string(), value);
    }

    /// Visit count of a knot/stitch by dotted path, e.g. `"gate"`.
    pub fn visit_count(&self, path: &str) -> i64 {
        let components: Vec<String> = if path.is_empty() {
            Vec::new()
        } else {
            path.split('.').map(str::to_string).collect()
        };
        self.state.visit_count(&components)
    }

    /// Advance until the next newline, choice point block, or story end.
    /// Returns the line without its trailing newline. If choices follow
    /// the line they are already collected when this returns, so
    /// `current_choices()` is valid immediately (Ink semantics).
    pub fn continue_line(&mut self) -> Result<String> {
        self.state.current_tags.clear();
        self.run(RunMode::Line)?;
        let line = std::mem::take(&mut self.state.output[0]);
        Ok(line.trim_end_matches('\n').to_string())
    }

    /// Advance until choices block or the story ends; returns all text.
    pub fn continue_maximally(&mut self) -> Result<String> {
        self.state.current_tags.clear();
        self.run(RunMode::Maximal)?;
        Ok(std::mem::take(&mut self.state.output[0]))
    }

    pub fn choose_choice_index(&mut self, index: usize) -> Result<()> {
        let visible: Vec<PendingChoice> = self
            .state
            .pending_choices
            .iter()
            .filter(|c| !c.invisible_default)
            .cloned()
            .collect();
        let choice = visible
            .get(index)
            .cloned()
            .ok_or(NarrativeError::InvalidChoice(index))?;
        self.take_choice(choice);
        Ok(())
    }

    pub(crate) fn take_choice(&mut self, choice: PendingChoice) {
        if choice.once_only {
            self.state.chosen_once.insert(choice.target.join("."));
        }
        self.state.pending_choices.clear();
        self.state.turn_index += 1;
        self.state.record_visit(&choice.target);
        self.state.pointer = Some(Pointer {
            container: choice.target,
            index: 0,
        });
    }
}
