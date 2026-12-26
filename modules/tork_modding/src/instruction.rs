use std::collections::BTreeMap;

use crate::error::{Error, Result};

/// One bytecode instruction. The instruction set is the sandbox: there
/// is no opcode for filesystem, network, process, environment, time or
/// randomness, so a mod cannot even express those operations. The only
/// way out of the VM is `HostCall`, resolved against the host whitelist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Instruction {
    Nop,
    Const(i64),
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Neg,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    /// Logical and/or/not over truthiness (non-zero is true), pushing 0/1.
    And,
    Or,
    Not,
    Dup,
    Drop,
    Swap,
    Over,
    LoadLocal(usize),
    StoreLocal(usize),
    /// Pop `n`, grow linear memory by `n` cells (bounded by the memory
    /// limit), push the base address of the new region.
    Alloc,
    /// Pop address, push memory[address].
    MemLoad,
    /// Pop value, pop address, store memory[address] = value.
    MemStore,
    Jump(usize),
    JumpIfFalse(usize),
    JumpIfTrue(usize),
    /// Call instruction index `target`; the top `arity` stack values
    /// become the callee's locals 0..arity.
    Call { target: usize, arity: usize },
    Ret,
    /// Call a whitelisted host function by name with `arity` stack args.
    HostCall { name: String, arity: usize },
    Halt,
}

/// An assembled (or hand-built) program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub instructions: Vec<Instruction>,
    pub labels: BTreeMap<String, usize>,
}

impl Program {
    pub fn new(instructions: Vec<Instruction>) -> Result<Program> {
        let program = Program {
            instructions,
            labels: BTreeMap::new(),
        };
        program.validate_targets()?;
        Ok(program)
    }

    pub fn len(&self) -> usize {
        self.instructions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.instructions.is_empty()
    }

    pub fn label_pc(&self, label: &str) -> Option<usize> {
        self.labels.get(label).copied()
    }

    /// Jump/call targets must land inside the program. Checked for
    /// hand-built bytecode too, so the VM never trusts its input.
    pub fn validate_targets(&self) -> Result<()> {
        if self.instructions.is_empty() {
            return Err(Error::InvalidProgram("program is empty".into()));
        }
        for (pc, ins) in self.instructions.iter().enumerate() {
            let target = match ins {
                Instruction::Jump(t)
                | Instruction::JumpIfFalse(t)
                | Instruction::JumpIfTrue(t) => Some(*t),
                Instruction::Call { target, .. } => Some(*target),
                _ => None,
            };
            if let Some(t) = target {
                if t >= self.instructions.len() {
                    return Err(Error::InvalidProgram(format!(
                        "instruction {pc} targets {t}, program has {} instructions",
                        self.instructions.len()
                    )));
                }
            }
        }
        Ok(())
    }
}
