//! Runtime values and Ink's native operators (`{"f^": "+"}` etc.).

use crate::error::{NarrativeError, Result};
use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Int(i64),
    Float(f64),
    Bool(bool),
    String(String),
    /// A divert target value (`{"^->": "knot.stitch"}`), stored resolved.
    DivertTarget(String),
    Void,
}

impl Value {
    pub fn truthy(&self) -> bool {
        match self {
            Value::Bool(b) => *b,
            Value::Int(i) => *i != 0,
            Value::Float(f) => *f != 0.0,
            Value::String(s) => !s.is_empty(),
            Value::DivertTarget(_) => true,
            Value::Void => false,
        }
    }

    pub fn as_int(&self) -> Option<i64> {
        match self {
            Value::Int(i) => Some(*i),
            Value::Float(f) => Some(*f as i64),
            Value::Bool(b) => Some(*b as i64),
            _ => None,
        }
    }

    pub fn as_float(&self) -> Option<f64> {
        match self {
            Value::Int(i) => Some(*i as f64),
            Value::Float(f) => Some(*f),
            _ => None,
        }
    }

    fn type_name(&self) -> &'static str {
        match self {
            Value::Int(_) => "int",
            Value::Float(_) => "float",
            Value::Bool(_) => "bool",
            Value::String(_) => "string",
            Value::DivertTarget(_) => "divert target",
            Value::Void => "void",
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Int(i) => write!(f, "{i}"),
            Value::Float(v) => {
                if v.fract() == 0.0 && v.is_finite() {
                    write!(f, "{v:.1}")
                } else {
                    write!(f, "{v}")
                }
            }
            Value::Bool(b) => write!(f, "{b}"),
            Value::String(s) => write!(f, "{s}"),
            Value::DivertTarget(p) => write!(f, "{p}"),
            Value::Void => Ok(()),
        }
    }
}

fn pop(stack: &mut Vec<Value>) -> Result<Value> {
    stack.pop().ok_or(NarrativeError::StackUnderflow)
}

fn numeric_pair(a: &Value, b: &Value) -> Option<(f64, f64, bool)> {
    // (a, b, both_int)
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => Some((*x as f64, *y as f64, true)),
        _ => match (a.as_float(), b.as_float()) {
            (Some(x), Some(y)) => Some((x, y, false)),
            _ => None,
        },
    }
}

/// Apply one Ink native function to the evaluation stack.
pub fn apply_native(name: &str, stack: &mut Vec<Value>) -> Result<()> {
    match name {
        // Unary operators.
        "!" => {
            let a = pop(stack)?;
            stack.push(Value::Bool(!a.truthy()));
        }
        "_" => {
            let a = pop(stack)?;
            match a {
                Value::Int(i) => stack.push(Value::Int(-i)),
                Value::Float(f) => stack.push(Value::Float(-f)),
                other => {
                    return Err(NarrativeError::TypeError(format!(
                        "cannot negate {}",
                        other.type_name()
                    )))
                }
            }
        }
        "floor" | "ceil" | "int" | "float" => {
            let a = pop(stack)?;
            let f = a.as_float().ok_or_else(|| {
                NarrativeError::TypeError(format!("{name} on {}", a.type_name()))
            })?;
            stack.push(match name {
                "floor" => Value::Int(f.floor() as i64),
                "ceil" => Value::Int(f.ceil() as i64),
                "int" => Value::Int(f as i64),
                _ => Value::Float(f),
            });
        }
        // Binary operators.
        "+" | "-" | "*" | "/" | "%" | "==" | "!=" | "<" | ">" | "<=" | ">=" | "&&"
        | "||" | "min" | "max" | "pow" => {
            let b = pop(stack)?;
            let a = pop(stack)?;
            stack.push(binary(name, &a, &b)?);
        }
        // List operators and anything else are outside the subset.
        other => {
            return Err(NarrativeError::Unsupported(format!(
                "native function {other:?} (lists are not supported)"
            )))
        }
    }
    Ok(())
}

fn binary(op: &str, a: &Value, b: &Value) -> Result<Value> {
    match op {
        "&&" => return Ok(Value::Bool(a.truthy() && b.truthy())),
        "||" => return Ok(Value::Bool(a.truthy() || b.truthy())),
        "+" => {
            if let (Value::String(x), _) | (_, Value::String(x)) = (a, b) {
                let _ = x;
                return Ok(Value::String(format!("{a}{b}")));
            }
        }
        "==" | "!=" => {
            let equal = values_equal(a, b);
            return Ok(Value::Bool(if op == "==" { equal } else { !equal }));
        }
        _ => {}
    }
    let (x, y, both_int) = numeric_pair(a, b).ok_or_else(|| {
        NarrativeError::TypeError(format!(
            "cannot apply {op} to {} and {}",
            a.type_name(),
            b.type_name()
        ))
    })?;
    let int_result = |v: f64| {
        if both_int {
            Value::Int(v as i64)
        } else {
            Value::Float(v)
        }
    };
    Ok(match op {
        "+" => int_result(x + y),
        "-" => int_result(x - y),
        "*" => int_result(x * y),
        "/" => {
            if y == 0.0 {
                return Err(NarrativeError::TypeError("division by zero".to_string()));
            }
            // Ink: int/int truncates; any float operand makes it float.
            int_result(x / y)
        }
        "%" => {
            if y == 0.0 {
                return Err(NarrativeError::TypeError("modulo by zero".to_string()));
            }
            int_result(x % y)
        }
        "<" => Value::Bool(x < y),
        ">" => Value::Bool(x > y),
        "<=" => Value::Bool(x <= y),
        ">=" => Value::Bool(x >= y),
        "min" => int_result(x.min(y)),
        "max" => int_result(x.max(y)),
        "pow" => {
            if both_int && y >= 0.0 && y <= 62.0 {
                Value::Int((x as i64).pow(y as u32))
            } else {
                Value::Float(x.powf(y))
            }
        }
        _ => unreachable!("binary op {op}"),
    })
}

fn values_equal(a: &Value, b: &Value) -> bool {
    if let Some((x, y, _)) = numeric_pair(a, b) {
        return x == y;
    }
    a == b
}
