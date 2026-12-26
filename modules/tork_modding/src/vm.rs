use std::collections::BTreeSet;
use std::panic::{catch_unwind, AssertUnwindSafe};

use crate::error::{Error, Result};
use crate::host::HostRegistry;
use crate::instruction::{Instruction, Program};
use crate::limits::Limits;
use crate::permission::Permission;

/// Result of a finished run. `value` is the top of the stack at
/// `halt`/`ret` from the entry frame (0 if the stack was empty).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    pub value: i64,
    pub fuel_used: u64,
    pub host_calls: u64,
}

struct Frame {
    return_pc: Option<usize>,
    locals: Vec<i64>,
    /// Operand-stack depth below which this frame may not pop, so a
    /// callee cannot consume its caller's values.
    stack_floor: usize,
}

/// The deterministic stack VM. Determinism: integer-only arithmetic
/// with checked overflow, no time/randomness/IO opcodes, fuel counted
/// in instructions. Same program + same host answers = same outcome
/// and same `fuel_used`, on every run and platform.
pub struct Vm {
    limits: Limits,
    granted: BTreeSet<Permission>,
}

impl Vm {
    pub fn new(limits: Limits, granted: BTreeSet<Permission>) -> Result<Vm> {
        limits.validate()?;
        Ok(Vm { limits, granted })
    }

    pub fn limits(&self) -> Limits {
        self.limits
    }

    /// Preflight check, run before execution: targets in range, locals
    /// and arities within limits, and every host call whitelisted,
    /// arity-correct and covered by a granted permission. A mod that
    /// tries to call an unregistered host function is rejected here,
    /// before a single instruction runs.
    pub fn validate(&self, program: &Program, host: &HostRegistry) -> Result<()> {
        program.validate_targets()?;
        for ins in &program.instructions {
            match ins {
                Instruction::LoadLocal(i) | Instruction::StoreLocal(i) => {
                    if *i >= self.limits.max_locals {
                        return Err(Error::LocalOutOfBounds {
                            index: *i,
                            limit: self.limits.max_locals,
                        });
                    }
                }
                Instruction::Call { arity, .. } => {
                    if *arity > self.limits.max_locals {
                        return Err(Error::InvalidProgram(format!(
                            "call arity {arity} exceeds max_locals {}",
                            self.limits.max_locals
                        )));
                    }
                }
                Instruction::HostCall { name, arity } => {
                    let entry = host
                        .get(name)
                        .ok_or_else(|| Error::HostNotWhitelisted(name.clone()))?;
                    if *arity > self.limits.max_host_args {
                        return Err(Error::InvalidProgram(format!(
                            "host call '{name}' arity {arity} exceeds max_host_args {}",
                            self.limits.max_host_args
                        )));
                    }
                    if entry.arity != *arity {
                        return Err(Error::HostArityMismatch {
                            name: name.clone(),
                            expected: entry.arity,
                            got: *arity,
                        });
                    }
                    if let Some(perm) = entry.permission {
                        if !self.granted.contains(&perm) {
                            return Err(Error::PermissionDenied {
                                permission: perm.to_string(),
                                context: format!(
                                    "host function '{name}' requires it, mod did not declare it"
                                ),
                            });
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Run from instruction 0.
    pub fn run(&self, program: &Program, host: &HostRegistry) -> Result<Outcome> {
        self.run_at(program, host, 0)
    }

    /// Run from a label (the manifest entry point).
    pub fn run_entry(
        &self,
        program: &Program,
        host: &HostRegistry,
        entry_label: &str,
    ) -> Result<Outcome> {
        let pc = program.label_pc(entry_label).ok_or_else(|| {
            Error::InvalidProgram(format!("entry label '{entry_label}' not found"))
        })?;
        self.run_at(program, host, pc)
    }

    fn run_at(&self, program: &Program, host: &HostRegistry, start_pc: usize) -> Result<Outcome> {
        self.validate(program, host)?;
        if start_pc >= program.len() {
            return Err(Error::InvalidProgram(format!(
                "start pc {start_pc} out of range"
            )));
        }

        let limits = self.limits;
        let mut stack: Vec<i64> = Vec::new();
        let mut memory: Vec<i64> = vec![0; limits.initial_memory_cells];
        let mut frames: Vec<Frame> = vec![Frame {
            return_pc: None,
            locals: vec![0; limits.max_locals],
            stack_floor: 0,
        }];
        let mut pc = start_pc;
        let mut fuel_used: u64 = 0;
        let mut host_calls: u64 = 0;

        macro_rules! charge {
            ($amount:expr) => {{
                fuel_used = fuel_used.saturating_add($amount);
                if fuel_used > limits.fuel {
                    return Err(Error::FuelExhausted {
                        pc,
                        limit: limits.fuel,
                    });
                }
            }};
        }
        macro_rules! push {
            ($value:expr) => {{
                if stack.len() >= limits.max_stack {
                    return Err(Error::StackOverflow {
                        limit: limits.max_stack,
                    });
                }
                stack.push($value);
            }};
        }
        macro_rules! pop {
            () => {{
                let floor = frames.last().map(|f| f.stack_floor).unwrap_or(0);
                if stack.len() <= floor {
                    return Err(Error::StackUnderflow { pc });
                }
                stack.pop().expect("checked above")
            }};
        }
        macro_rules! binop {
            ($op:expr) => {{
                let b = pop!();
                let a = pop!();
                let op: fn(i64, i64) -> Result<i64> = $op;
                push!(op(a, b)?);
                pc += 1;
            }};
        }

        loop {
            if pc >= program.len() {
                // Falling off the end is a halt with the stack top.
                return Ok(Outcome {
                    value: stack.last().copied().unwrap_or(0),
                    fuel_used,
                    host_calls,
                });
            }
            charge!(1);
            match &program.instructions[pc] {
                Instruction::Nop => pc += 1,
                Instruction::Const(v) => {
                    push!(*v);
                    pc += 1;
                }
                Instruction::Add => binop!(|a, b| a.checked_add(b).ok_or(Error::ArithmeticOverflow)),
                Instruction::Sub => binop!(|a, b| a.checked_sub(b).ok_or(Error::ArithmeticOverflow)),
                Instruction::Mul => binop!(|a, b| a.checked_mul(b).ok_or(Error::ArithmeticOverflow)),
                Instruction::Div => binop!(|a, b| {
                    if b == 0 {
                        Err(Error::DivisionByZero)
                    } else {
                        a.checked_div(b).ok_or(Error::ArithmeticOverflow)
                    }
                }),
                Instruction::Mod => binop!(|a, b| {
                    if b == 0 {
                        Err(Error::DivisionByZero)
                    } else {
                        a.checked_rem(b).ok_or(Error::ArithmeticOverflow)
                    }
                }),
                Instruction::Neg => {
                    let a = pop!();
                    push!(a.checked_neg().ok_or(Error::ArithmeticOverflow)?);
                    pc += 1;
                }
                Instruction::Eq => binop!(|a, b| Ok((a == b) as i64)),
                Instruction::Ne => binop!(|a, b| Ok((a != b) as i64)),
                Instruction::Lt => binop!(|a, b| Ok((a < b) as i64)),
                Instruction::Le => binop!(|a, b| Ok((a <= b) as i64)),
                Instruction::Gt => binop!(|a, b| Ok((a > b) as i64)),
                Instruction::Ge => binop!(|a, b| Ok((a >= b) as i64)),
                Instruction::And => binop!(|a, b| Ok((a != 0 && b != 0) as i64)),
                Instruction::Or => binop!(|a, b| Ok((a != 0 || b != 0) as i64)),
                Instruction::Not => {
                    let a = pop!();
                    push!((a == 0) as i64);
                    pc += 1;
                }
                Instruction::Dup => {
                    let floor = frames.last().map(|f| f.stack_floor).unwrap_or(0);
                    if stack.len() <= floor {
                        return Err(Error::StackUnderflow { pc });
                    }
                    let v = *stack.last().expect("checked above");
                    push!(v);
                    pc += 1;
                }
                Instruction::Drop => {
                    pop!();
                    pc += 1;
                }
                Instruction::Swap => {
                    let b = pop!();
                    let a = pop!();
                    push!(b);
                    push!(a);
                    pc += 1;
                }
                Instruction::Over => {
                    let floor = frames.last().map(|f| f.stack_floor).unwrap_or(0);
                    if stack.len() < floor + 2 {
                        return Err(Error::StackUnderflow { pc });
                    }
                    let v = stack[stack.len() - 2];
                    push!(v);
                    pc += 1;
                }
                Instruction::LoadLocal(i) => {
                    let v = frames
                        .last()
                        .and_then(|f| f.locals.get(*i).copied())
                        .ok_or(Error::LocalOutOfBounds {
                            index: *i,
                            limit: limits.max_locals,
                        })?;
                    push!(v);
                    pc += 1;
                }
                Instruction::StoreLocal(i) => {
                    if *i >= limits.max_locals {
                        return Err(Error::LocalOutOfBounds {
                            index: *i,
                            limit: limits.max_locals,
                        });
                    }
                    let v = pop!();
                    frames.last_mut().expect("entry frame").locals[*i] = v;
                    pc += 1;
                }
                Instruction::Alloc => {
                    let n = pop!();
                    if n < 0 {
                        return Err(Error::InvalidProgram(format!(
                            "alloc with negative size {n}"
                        )));
                    }
                    let requested = memory.len().saturating_add(n as usize);
                    if requested > limits.max_memory_cells {
                        return Err(Error::MemoryLimit {
                            requested_cells: requested,
                            limit: limits.max_memory_cells,
                        });
                    }
                    let base = memory.len() as i64;
                    memory.resize(requested, 0);
                    push!(base);
                    pc += 1;
                }
                Instruction::MemLoad => {
                    let addr = pop!();
                    if addr < 0 || addr as usize >= memory.len() {
                        return Err(Error::MemoryOutOfBounds {
                            address: addr,
                            memory_cells: memory.len(),
                        });
                    }
                    let v = memory[addr as usize];
                    push!(v);
                    pc += 1;
                }
                Instruction::MemStore => {
                    let value = pop!();
                    let addr = pop!();
                    if addr < 0 || addr as usize >= memory.len() {
                        return Err(Error::MemoryOutOfBounds {
                            address: addr,
                            memory_cells: memory.len(),
                        });
                    }
                    memory[addr as usize] = value;
                    pc += 1;
                }
                Instruction::Jump(t) => pc = *t,
                Instruction::JumpIfFalse(t) => {
                    let v = pop!();
                    pc = if v == 0 { *t } else { pc + 1 };
                }
                Instruction::JumpIfTrue(t) => {
                    let v = pop!();
                    pc = if v != 0 { *t } else { pc + 1 };
                }
                Instruction::Call { target, arity } => {
                    if frames.len() >= limits.max_call_depth {
                        return Err(Error::CallDepthLimit {
                            limit: limits.max_call_depth,
                        });
                    }
                    let floor = frames.last().map(|f| f.stack_floor).unwrap_or(0);
                    if stack.len() < floor + arity {
                        return Err(Error::StackUnderflow { pc });
                    }
                    let args: Vec<i64> = stack.split_off(stack.len() - arity);
                    let mut locals = vec![0; limits.max_locals];
                    locals[..*arity].copy_from_slice(&args);
                    frames.push(Frame {
                        return_pc: Some(pc + 1),
                        locals,
                        stack_floor: stack.len(),
                    });
                    pc = *target;
                }
                Instruction::Ret => {
                    let frame = frames.pop().expect("entry frame");
                    if frames.is_empty() {
                        return Ok(Outcome {
                            value: stack.last().copied().unwrap_or(0),
                            fuel_used,
                            host_calls,
                        });
                    }
                    let value = if stack.len() > frame.stack_floor {
                        *stack.last().expect("checked above")
                    } else {
                        0
                    };
                    stack.truncate(frame.stack_floor);
                    push!(value);
                    pc = frame.return_pc.expect("non-entry frame has return pc");
                }
                Instruction::HostCall { name, arity } => {
                    charge!(limits.host_call_fuel);
                    // Re-checked at the call site, not only in
                    // validate(): the whitelist is enforced even if a
                    // caller skipped preflight.
                    let entry = host
                        .get(name)
                        .ok_or_else(|| Error::HostNotWhitelisted(name.clone()))?;
                    if let Some(perm) = entry.permission {
                        if !self.granted.contains(&perm) {
                            return Err(Error::PermissionDenied {
                                permission: perm.to_string(),
                                context: format!("host function '{name}' requires it"),
                            });
                        }
                    }
                    if entry.arity != *arity {
                        return Err(Error::HostArityMismatch {
                            name: name.clone(),
                            expected: entry.arity,
                            got: *arity,
                        });
                    }
                    let floor = frames.last().map(|f| f.stack_floor).unwrap_or(0);
                    if stack.len() < floor + arity {
                        return Err(Error::StackUnderflow { pc });
                    }
                    let args: Vec<i64> = stack.split_off(stack.len() - arity);
                    host_calls += 1;
                    // A panicking host function is contained and
                    // reported; it must not unwind through the VM.
                    let result = catch_unwind(AssertUnwindSafe(|| (entry.func)(&args)));
                    let value = match result {
                        Ok(Ok(v)) => v,
                        Ok(Err(message)) => {
                            return Err(Error::HostError {
                                name: name.clone(),
                                message,
                            })
                        }
                        Err(_) => {
                            return Err(Error::HostError {
                                name: name.clone(),
                                message: "host function panicked (contained)".into(),
                            })
                        }
                    };
                    push!(value);
                    pc += 1;
                }
                Instruction::Halt => {
                    return Ok(Outcome {
                        value: stack.last().copied().unwrap_or(0),
                        fuel_used,
                        host_calls,
                    });
                }
            }
        }
    }
}
