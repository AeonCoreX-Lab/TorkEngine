use std::collections::BTreeMap;

use crate::error::{Error, Result};
use crate::instruction::{Instruction, Program};

/// Assemble the text format into bytecode.
///
/// ```text
/// ; comment (# also works)
/// main:
///     const 10        ; push literal (alias: push)
///     call fib 1      ; top 1 stack value becomes callee local 0
///     halt
/// fib:
///     load 0          ; local 0
///     const 2
///     lt
///     jz rec          ; jump if false (jnz = jump if true, jmp = always)
///     load 0
///     ret
/// rec:
///     load 0
///     const 1
///     sub
///     call fib 1
///     host log_value 1  ; whitelisted host call, 1 argument
///     ret
/// ```
///
/// Mnemonics are case-insensitive. Unknown mnemonics — including
/// escape attempts like `syscall`, `open_file` or `net_connect` — are
/// assemble errors: the instruction set simply has no such opcode.
pub fn assemble(source: &str) -> Result<Program> {
    // Pass 1: collect labels and raw instruction lines.
    let mut labels: BTreeMap<String, usize> = BTreeMap::new();
    let mut raw: Vec<(usize, Vec<String>)> = Vec::new(); // (line, tokens)

    for (idx, raw_line) in source.lines().enumerate() {
        let line = idx + 1;
        let no_comment = raw_line
            .split(';')
            .next()
            .unwrap_or("")
            .split('#')
            .next()
            .unwrap_or("")
            .trim();
        if no_comment.is_empty() {
            continue;
        }
        let mut rest = no_comment;
        // One or more `label:` prefixes, optionally followed by an
        // instruction on the same line.
        loop {
            let Some(colon) = rest.find(':') else { break };
            let candidate = rest[..colon].trim();
            if candidate.is_empty()
                || candidate.contains(char::is_whitespace)
                || !candidate
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_')
                || candidate.chars().next().is_some_and(|c| c.is_ascii_digit())
            {
                break;
            }
            if labels.contains_key(candidate) {
                return Err(assemble_err(line, format!("duplicate label '{candidate}'")));
            }
            labels.insert(candidate.to_string(), raw.len());
            rest = rest[colon + 1..].trim();
            if rest.is_empty() {
                break;
            }
        }
        if rest.is_empty() {
            continue;
        }
        raw.push((
            line,
            rest.split_whitespace().map(|s| s.to_string()).collect(),
        ));
    }

    if raw.is_empty() {
        return Err(assemble_err(0, "program is empty".into()));
    }
    // A label at the very end points past the last instruction; that is
    // only an error if something jumps to it (checked in pass 2).
    let mut instructions = Vec::with_capacity(raw.len());
    for (line, tokens) in &raw {
        instructions.push(parse_instruction(*line, tokens, &labels, raw.len())?);
    }

    let program = Program {
        instructions,
        labels,
    };
    program.validate_targets()?;
    Ok(program)
}

fn assemble_err(line: usize, message: String) -> Error {
    Error::Assemble { line, message }
}

const FORBIDDEN_MNEMONICS: &[&str] = &[
    "syscall",
    "open",
    "open_file",
    "read_file",
    "write_file",
    "net_connect",
    "connect",
    "socket",
    "exec",
    "spawn_process",
    "getenv",
    "ffi",
    "load_library",
    "time",
    "random",
    "print",
];

fn parse_instruction(
    line: usize,
    tokens: &[String],
    labels: &BTreeMap<String, usize>,
    program_len: usize,
) -> Result<Instruction> {
    let mnemonic = tokens[0].to_ascii_lowercase();
    let args = &tokens[1..];

    let no_args = |ins: Instruction| -> Result<Instruction> {
        if args.is_empty() {
            Ok(ins)
        } else {
            Err(assemble_err(
                line,
                format!("'{mnemonic}' takes no operands"),
            ))
        }
    };
    let one_usize = |what: &str| -> Result<usize> {
        if args.len() != 1 {
            return Err(assemble_err(
                line,
                format!("'{mnemonic}' takes one {what} operand"),
            ));
        }
        args[0].parse::<usize>().map_err(|_| {
            assemble_err(line, format!("invalid {what} '{}'", args[0]))
        })
    };
    let label_target = |name: &str| -> Result<usize> {
        match labels.get(name) {
            Some(&pc) if pc < program_len => Ok(pc),
            Some(_) => Err(assemble_err(
                line,
                format!("label '{name}' points past the end of the program"),
            )),
            None => Err(assemble_err(line, format!("unknown label '{name}'"))),
        }
    };

    match mnemonic.as_str() {
        "nop" => no_args(Instruction::Nop),
        "const" | "push" => {
            if args.len() != 1 {
                return Err(assemble_err(line, "'const' takes one integer operand".into()));
            }
            let value: i64 = args[0].parse().map_err(|_| {
                assemble_err(line, format!("invalid integer '{}'", args[0]))
            })?;
            Ok(Instruction::Const(value))
        }
        "add" => no_args(Instruction::Add),
        "sub" => no_args(Instruction::Sub),
        "mul" => no_args(Instruction::Mul),
        "div" => no_args(Instruction::Div),
        "mod" => no_args(Instruction::Mod),
        "neg" => no_args(Instruction::Neg),
        "eq" => no_args(Instruction::Eq),
        "ne" => no_args(Instruction::Ne),
        "lt" => no_args(Instruction::Lt),
        "le" => no_args(Instruction::Le),
        "gt" => no_args(Instruction::Gt),
        "ge" => no_args(Instruction::Ge),
        "and" => no_args(Instruction::And),
        "or" => no_args(Instruction::Or),
        "not" => no_args(Instruction::Not),
        "dup" => no_args(Instruction::Dup),
        "drop" => no_args(Instruction::Drop),
        "swap" => no_args(Instruction::Swap),
        "over" => no_args(Instruction::Over),
        "load" => Ok(Instruction::LoadLocal(one_usize("local index")?)),
        "store" => Ok(Instruction::StoreLocal(one_usize("local index")?)),
        "alloc" => no_args(Instruction::Alloc),
        "memload" => no_args(Instruction::MemLoad),
        "memstore" => no_args(Instruction::MemStore),
        "jmp" | "jump" => {
            if args.len() != 1 {
                return Err(assemble_err(line, "'jmp' takes one label operand".into()));
            }
            Ok(Instruction::Jump(label_target(&args[0])?))
        }
        "jz" | "jump_if_false" => {
            if args.len() != 1 {
                return Err(assemble_err(line, "'jz' takes one label operand".into()));
            }
            Ok(Instruction::JumpIfFalse(label_target(&args[0])?))
        }
        "jnz" | "jump_if_true" => {
            if args.len() != 1 {
                return Err(assemble_err(line, "'jnz' takes one label operand".into()));
            }
            Ok(Instruction::JumpIfTrue(label_target(&args[0])?))
        }
        "call" => {
            if args.is_empty() || args.len() > 2 {
                return Err(assemble_err(
                    line,
                    "'call' takes a label and an optional arity".into(),
                ));
            }
            let arity = if args.len() == 2 {
                args[1].parse::<usize>().map_err(|_| {
                    assemble_err(line, format!("invalid call arity '{}'", args[1]))
                })?
            } else {
                0
            };
            Ok(Instruction::Call {
                target: label_target(&args[0])?,
                arity,
            })
        }
        "host" | "hostcall" => {
            if args.len() != 2 {
                return Err(assemble_err(
                    line,
                    "'host' takes a function name and an arity".into(),
                ));
            }
            let arity = args[1].parse::<usize>().map_err(|_| {
                assemble_err(line, format!("invalid host arity '{}'", args[1]))
            })?;
            Ok(Instruction::HostCall {
                name: args[0].clone(),
                arity,
            })
        }
        "ret" => no_args(Instruction::Ret),
        "halt" => no_args(Instruction::Halt),
        other if FORBIDDEN_MNEMONICS.contains(&other) => Err(assemble_err(
            line,
            format!(
                "'{other}' is not available in the mod sandbox: no filesystem, network, \
                 process, environment, time or randomness access; use a whitelisted host call"
            ),
        )),
        other => Err(assemble_err(line, format!("unknown instruction '{other}'"))),
    }
}
