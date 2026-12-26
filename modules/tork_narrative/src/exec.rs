//! Execution core of the Ink VM (see `story.rs` for the public API):
//! the step loop, choice blocking, node execution, diverts and calls.

use crate::error::{NarrativeError, Result};
use crate::node::{choice_flags, Container, DivertKind, Node};
use crate::state::{Frame, PendingChoice, Pointer, VmState};
use crate::story::{Flow, RunMode, Story};
use crate::value::{apply_native, Value};
use std::collections::HashMap;

const STEP_LIMIT: usize = 1_000_000;

impl Story {

    pub(crate) fn run(&mut self, mode: RunMode) -> Result<()> {
        let mut steps = 0usize;
        // Checkpoint taken just after the first newline of a line, so
        // look-ahead (collecting following choices) can roll back if more
        // substantive text turns out to belong to the next line.
        let mut line_checkpoint: Option<VmState> = None;
        loop {
            steps += 1;
            if steps > STEP_LIMIT {
                return Err(NarrativeError::StepLimit);
            }
            if self.state.ended || self.state.pointer.is_none() {
                break;
            }
            // Peek: block on choices / auto-take invisible default /
            // return from an exhausted container.
            match self.peek_flow()? {
                Peek::Blocked => break,
                Peek::Handled => continue,
                Peek::Execute => {}
            }
            let node = self.next_node()?;
            match self.execute_node(node, &mode, &mut line_checkpoint)? {
                Flow::Continue => {}
                Flow::LineOverflow => {
                    if let Some(checkpoint) = line_checkpoint.take() {
                        self.state = checkpoint;
                    }
                    break;
                }
            }
            // Look-ahead ends when execution blocks on the collected
            // choices (peek_flow) or the story ends; collecting the first
            // choice must not stop it, later choices may follow.
            if mode == RunMode::Line && line_checkpoint.is_some() && self.state.ended {
                break;
            }
        }
        Ok(())
    }

    fn peek_flow(&mut self) -> Result<Peek> {
        let pointer = match &self.state.pointer {
            Some(p) => p.clone(),
            None => return Ok(Peek::Blocked),
        };
        let container = self.container_at(&pointer.container)?;
        if pointer.index >= container.content.len() {
            // Container exhausted: return from tunnel/function, else end.
            if let Some(frame) = self.state.call_stack.pop() {
                self.state.pointer = frame.return_pointer;
            } else if self.state.has_visible_choices() {
                return Ok(Peek::Blocked);
            } else if let Some(default) = self.take_invisible_default() {
                self.take_choice(default);
            } else {
                self.state.ended = true;
            }
            return Ok(Peek::Handled);
        }
        let node = &container.content[pointer.index];
        let blocks_on_choices = match node {
            Node::Divert {
                kind: DivertKind::Normal,
                conditional: false,
                ..
            } => true,
            Node::Control(token) => token == "done" || token == "end",
            _ => false,
        };
        if blocks_on_choices && !self.state.pending_choices.is_empty() {
            if self.state.has_visible_choices() {
                return Ok(Peek::Blocked);
            }
            if let Some(default) = self.take_invisible_default() {
                self.take_choice(default);
                return Ok(Peek::Handled);
            }
        }
        Ok(Peek::Execute)
    }

    fn take_invisible_default(&mut self) -> Option<PendingChoice> {
        self.state
            .pending_choices
            .iter()
            .find(|c| c.invisible_default)
            .cloned()
    }

    fn container_at(&self, path: &[String]) -> Result<&Container> {
        self.root
            .at_path(path)
            .ok_or_else(|| NarrativeError::InvalidPath(path.join(".")))
    }

    fn next_node(&mut self) -> Result<Node> {
        let pointer = self
            .state
            .pointer
            .clone()
            .ok_or(NarrativeError::StackUnderflow)?;
        let container = self.container_at(&pointer.container)?;
        let node = container
            .content
            .get(pointer.index)
            .cloned()
            .ok_or(NarrativeError::StackUnderflow)?;
        if let Some(current) = &mut self.state.pointer {
            current.index += 1;
        }
        Ok(node)
    }

    /// Resolve a divert/choice/count path against the container that
    /// contains the current node. Absolute: `knot.stitch`. Relative:
    /// `.^.^.g-0` where each `^` climbs one level from the node's own
    /// position (container path + index), matching inklecate output.
    fn resolve_path(&self, path: &str, from: &Pointer) -> Result<Vec<String>> {
        if path.is_empty() {
            return Err(NarrativeError::InvalidPath(path.to_string()));
        }
        let mut stack: Vec<String> = if path.starts_with('.') || path.starts_with('^') {
            let mut base = from.container.clone();
            base.push("\u{1}index".to_string());
            base
        } else {
            Vec::new()
        };
        for component in path.split('.') {
            match component {
                "" => {}
                "^" => {
                    if stack.pop().is_none() {
                        return Err(NarrativeError::InvalidPath(path.to_string()));
                    }
                }
                name => stack.push(name.to_string()),
            }
        }
        if stack.iter().any(|c| c == "\u{1}index") {
            return Err(NarrativeError::InvalidPath(path.to_string()));
        }
        // Validate the target exists (END/DONE handled by callers).
        self.container_at(&stack)?;
        Ok(stack)
    }

    fn current_pointer(&self) -> Pointer {
        self.state.pointer.clone().unwrap_or_else(Pointer::root)
    }

    fn pop_value(&mut self) -> Result<Value> {
        self.state
            .eval_stack
            .pop()
            .ok_or(NarrativeError::StackUnderflow)
    }

    /// Append output text. Returns LineOverflow when substantive text
    /// arrives after a completed line during look-ahead.
    fn emit(
        &mut self,
        text: &str,
        mode: &RunMode,
        line_checkpoint: &Option<VmState>,
    ) -> Flow {
        let in_capture = self.state.output.len() > 1;
        let mut text = text;
        if self.state.suppress_leading_ws && !in_capture {
            text = text.trim_start_matches([' ', '\t', '\n']);
            if !text.is_empty() {
                self.state.suppress_leading_ws = false;
            }
        }
        if !in_capture
            && *mode == RunMode::Line
            && line_checkpoint.is_some()
            && text.chars().any(|c| !c.is_whitespace())
        {
            return Flow::LineOverflow;
        }
        if let Some(buffer) = self.state.output.last_mut() {
            buffer.push_str(text);
        }
        Flow::Continue
    }

    fn execute_node(
        &mut self,
        node: Node,
        mode: &RunMode,
        line_checkpoint: &mut Option<VmState>,
    ) -> Result<Flow> {
        match node {
            Node::Text(text) => Ok(self.emit(&text, mode, line_checkpoint)),
            Node::Newline => {
                if self.state.output.len() > 1 {
                    // Newline inside a string capture is literal text.
                    if let Some(buffer) = self.state.output.last_mut() {
                        buffer.push('\n');
                    }
                    return Ok(Flow::Continue);
                }
                if self.state.suppress_leading_ws {
                    // Glue suppresses the following newline as well.
                    return Ok(Flow::Continue);
                }
                if *mode == RunMode::Line && line_checkpoint.is_some() {
                    // Second newline: the first line is complete; roll
                    // back to just after it so blank lines come next call.
                    return Ok(Flow::LineOverflow);
                }
                self.state.output[0].push('\n');
                if *mode == RunMode::Line {
                    *line_checkpoint = Some(self.state.clone());
                }
                Ok(Flow::Continue)
            }
            Node::Glue => {
                if let Some(buffer) = self.state.output.last_mut() {
                    while buffer.ends_with([' ', '\t', '\n']) {
                        buffer.pop();
                    }
                }
                self.state.suppress_leading_ws = true;
                // Glue joins this line to the next: cancel the checkpoint.
                *line_checkpoint = None;
                Ok(Flow::Continue)
            }
            Node::Literal(value) => {
                self.state.eval_stack.push(value);
                Ok(Flow::Continue)
            }
            Node::Tag(tag) => {
                if *mode == RunMode::Line && line_checkpoint.is_some() {
                    // Tag after the newline belongs to the next line.
                    return Ok(Flow::LineOverflow);
                }
                self.state.current_tags.push(tag);
                Ok(Flow::Continue)
            }
            Node::Control(token) => self.execute_control(&token, mode, line_checkpoint),
            Node::Divert {
                target,
                conditional,
                variable,
                kind,
            } => self.execute_divert(target, conditional, variable, kind),
            Node::ChoicePoint { target, flags } => self.execute_choice(target, flags),
            Node::VarRef(name) => {
                let value = self.lookup_variable(&name)?;
                self.state.eval_stack.push(value);
                Ok(Flow::Continue)
            }
            Node::ReadCount(path) => {
                let from = self.current_pointer();
                let resolved = self.resolve_path(&path, &from)?;
                let count = self.state.visit_count(&resolved);
                self.state.eval_stack.push(Value::Int(count));
                Ok(Flow::Continue)
            }
            Node::Assign { name, is_temp } => {
                let value = self.pop_value()?;
                if is_temp {
                    match self.state.call_stack.last_mut() {
                        Some(frame) => {
                            frame.temps.insert(name, value);
                        }
                        None => {
                            self.state.global_temps.insert(name, value);
                        }
                    }
                } else {
                    self.state.variables.insert(name, value);
                }
                Ok(Flow::Continue)
            }
            Node::NativeFn(op) => {
                apply_native(&op, &mut self.state.eval_stack)?;
                Ok(Flow::Continue)
            }
            Node::DivertTargetValue(path) => {
                let from = self.current_pointer();
                let resolved = self.resolve_path(&path, &from)?;
                self.state
                    .eval_stack
                    .push(Value::DivertTarget(resolved.join(".")));
                Ok(Flow::Continue)
            }
            Node::Unsupported(what) => Err(NarrativeError::Unsupported(what)),
        }
    }

    fn lookup_variable(&self, name: &str) -> Result<Value> {
        for frame in self.state.call_stack.iter().rev() {
            if let Some(value) = frame.temps.get(name) {
                return Ok(value.clone());
            }
        }
        if let Some(value) = self.state.global_temps.get(name) {
            return Ok(value.clone());
        }
        self.state
            .variables
            .get(name)
            .cloned()
            .ok_or_else(|| NarrativeError::UndefinedVariable(name.to_string()))
    }

    fn execute_control(
        &mut self,
        token: &str,
        mode: &RunMode,
        line_checkpoint: &mut Option<VmState>,
    ) -> Result<Flow> {
        match token {
            "ev" | "/ev" | "nop" => {}
            "out" => {
                let value = self.pop_value()?;
                return Ok(self.emit(&value.to_string(), mode, line_checkpoint));
            }
            "pop" => {
                self.pop_value()?;
            }
            "du" => {
                let top = self
                    .state
                    .eval_stack
                    .last()
                    .cloned()
                    .ok_or(NarrativeError::StackUnderflow)?;
                self.state.eval_stack.push(top);
            }
            "str" => self.state.output.push(String::new()),
            "/str" => {
                if self.state.output.len() < 2 {
                    return Err(NarrativeError::StackUnderflow);
                }
                let captured = self.state.output.pop().unwrap();
                self.state.eval_stack.push(Value::String(captured));
            }
            "choiceCnt" => {
                let count = self.state.visible_choices().len() as i64;
                self.state.eval_stack.push(Value::Int(count));
            }
            "turn" => self.state.eval_stack.push(Value::Int(self.state.turn_index)),
            "turns" => {
                let target = self.pop_value()?;
                let path = match target {
                    Value::DivertTarget(p) => p,
                    other => {
                        return Err(NarrativeError::TypeError(format!(
                            "turns expects a divert target, got {other}"
                        )))
                    }
                };
                let last = self.state.visit_turns.get(&path).copied().unwrap_or(-1);
                let since = if last < 0 {
                    -1
                } else {
                    self.state.turn_index - last
                };
                self.state.eval_stack.push(Value::Int(since));
            }
            "readc" => {
                let target = self.pop_value()?;
                match target {
                    Value::DivertTarget(path) => {
                        let count = self
                            .state
                            .visits
                            .get(&path)
                            .copied()
                            .unwrap_or(0);
                        self.state.eval_stack.push(Value::Int(count));
                    }
                    other => {
                        return Err(NarrativeError::TypeError(format!(
                            "readc expects a divert target, got {other}"
                        )))
                    }
                }
            }
            "visit" => {
                let container = self.current_pointer().container;
                let count = self.state.visit_count(&container);
                self.state.eval_stack.push(Value::Int(count));
            }
            "rnd" => {
                let max = self.pop_value()?.as_int().unwrap_or(0);
                let min = self.pop_value()?.as_int().unwrap_or(0);
                let value = self.state.next_random(min, max);
                self.state.eval_stack.push(Value::Int(value));
            }
            "srnd" => {
                let seed = self.pop_value()?.as_int().unwrap_or(0);
                self.state.rng_state = (seed as u64) | 1;
            }
            "done" => {
                if let Some(frame) = self.state.call_stack.pop() {
                    self.state.pointer = frame.return_pointer;
                } else {
                    self.state.ended = true;
                }
            }
            "end" => {
                self.state.ended = true;
                self.state.pending_choices.clear();
            }
            "->->" => self.return_from_call()?,
            "seq" => {
                return Err(NarrativeError::Unsupported(
                    "sequences (seq) — conditional diverts cover branching; \
                     sequence state is not implemented"
                        .to_string(),
                ))
            }
            "thread" => {
                return Err(NarrativeError::Unsupported(
                    "threads (thread)".to_string(),
                ))
            }
            other => {
                return Err(NarrativeError::Unsupported(format!(
                    "control token {other:?}"
                )))
            }
        }
        Ok(Flow::Continue)
    }

    fn return_from_call(&mut self) -> Result<()> {
        match self.state.call_stack.pop() {
            Some(frame) => {
                self.state.pointer = frame.return_pointer;
                Ok(())
            }
            None => Err(NarrativeError::TypeError(
                "tunnel/function return (->->) with no caller".to_string(),
            )),
        }
    }

    fn execute_divert(
        &mut self,
        target: String,
        conditional: bool,
        variable: bool,
        kind: DivertKind,
    ) -> Result<Flow> {
        if conditional {
            let condition = self.pop_value()?;
            if !condition.truthy() {
                return Ok(Flow::Continue);
            }
        }
        if let DivertKind::External { args } = kind {
            let mut argv = Vec::with_capacity(args);
            for _ in 0..args {
                argv.push(self.pop_value()?);
            }
            argv.reverse();
            let function = self
                .externals
                .get(&target)
                .cloned()
                .ok_or_else(|| NarrativeError::UnknownExternal(target.clone()))?;
            let result = function(&argv);
            self.state.eval_stack.push(result);
            return Ok(Flow::Continue);
        }
        let target_path_string = if variable {
            match self.lookup_variable(&target)? {
                Value::DivertTarget(path) => path,
                other => {
                    return Err(NarrativeError::TypeError(format!(
                        "variable divert {target:?} holds {other}, not a divert target"
                    )))
                }
            }
        } else {
            target
        };
        match target_path_string.as_str() {
            "END" => {
                self.state.ended = true;
                self.state.pending_choices.clear();
                return Ok(Flow::Continue);
            }
            "DONE" => {
                if let Some(frame) = self.state.call_stack.pop() {
                    self.state.pointer = frame.return_pointer;
                } else {
                    self.state.ended = true;
                }
                return Ok(Flow::Continue);
            }
            "->->" => {
                self.return_from_call()?;
                return Ok(Flow::Continue);
            }
            _ => {}
        }
        let from = self.current_pointer();
        // from.index was already advanced past this node; relative paths
        // are resolved from the node's own position.
        let node_pointer = Pointer {
            container: from.container.clone(),
            index: from.index.saturating_sub(1),
        };
        let resolved = self.resolve_path(&target_path_string, &node_pointer)?;
        match kind {
            DivertKind::Tunnel | DivertKind::Function => {
                self.state.call_stack.push(Frame {
                    return_pointer: self.state.pointer.clone(),
                    temps: HashMap::new(),
                });
            }
            _ => {}
        }
        self.state.record_visit(&resolved);
        self.state.pointer = Some(Pointer {
            container: resolved,
            index: 0,
        });
        Ok(Flow::Continue)
    }

    fn execute_choice(&mut self, target: String, flags: u32) -> Result<Flow> {
        // Stack order pushed by the compiler: condition, start content,
        // choice-only content. Pop in reverse.
        let choice_only = if flags & choice_flags::HAS_CHOICE_ONLY_CONTENT != 0 {
            self.pop_value()?.to_string()
        } else {
            String::new()
        };
        let start = if flags & choice_flags::HAS_START_CONTENT != 0 {
            self.pop_value()?.to_string()
        } else {
            String::new()
        };
        let condition_ok = if flags & choice_flags::HAS_CONDITION != 0 {
            self.pop_value()?.truthy()
        } else {
            true
        };
        if !condition_ok {
            return Ok(Flow::Continue);
        }
        let from = self.current_pointer();
        let node_pointer = Pointer {
            container: from.container.clone(),
            index: from.index.saturating_sub(1),
        };
        let resolved = self.resolve_path(&target, &node_pointer)?;
        let once_only = flags & choice_flags::ONCE_ONLY != 0;
        if once_only && self.state.chosen_once.contains(&resolved.join(".")) {
            return Ok(Flow::Continue);
        }
        self.state.pending_choices.push(PendingChoice {
            text: format!("{start}{choice_only}"),
            target: resolved,
            once_only,
            invisible_default: flags & choice_flags::IS_INVISIBLE_DEFAULT != 0,
        });
        Ok(Flow::Continue)
    }
}

enum Peek {
    Blocked,
    Handled,
    Execute,
}
