//! Quirrel's dynamic value types and host-side signature declarations.
//!
//! Quirrel (like Squirrel, which it branched from) is dynamically
//! typed: every script value carries one of a fixed set of type tags
//! (`null`, `bool`, `integer`, `float`, `string`, `table`, `array`,
//! `function`, `class`, `instance`, `generator`, `thread`,
//! `userdata`, `weakref`). The signature text parsed here is
//! TorkEngine's own host declaration format — it is how the host
//! states, before any script runs, exactly what a script may call:
//!
//! ```text
//! function log(string) -> null
//! generator function patrol(Transform) -> table
//! ```
//!
//! A capitalised type name means "instance of that host class".
//! `any` is the explicit dynamic escape hatch: a parameter declared
//! `any` accepts every value, but an `any` value may only be passed
//! where `any` is expected (the host cannot prove more statically).

use crate::error::{Error, Result};
use std::fmt;
use std::str::FromStr;

/// Words a script can never use as a host function/class/field name
/// (Squirrel/Quirrel keywords). Registering one is a binding error,
/// not a runtime surprise inside the VM.
pub const RESERVED: &[&str] = &[
    "base", "break", "case", "catch", "class", "clone", "const", "constructor",
    "continue", "default", "delete", "do", "else", "enum", "extends", "false",
    "for", "foreach", "function", "if", "in", "instanceof", "local", "null",
    "resume", "return", "static", "switch", "this", "throw", "true", "try",
    "typeof", "while", "yield",
];

pub fn is_ident(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

pub fn is_reserved(s: &str) -> bool {
    RESERVED.contains(&s)
}

/// Host class names are capitalised identifiers (`Transform`), which
/// is what distinguishes them from built-in lowercase type tags.
pub fn is_class_name(s: &str) -> bool {
    is_ident(s) && s.chars().next().is_some_and(|c| c.is_ascii_uppercase())
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ValueType {
    Null,
    Bool,
    Integer,
    Float,
    String,
    Table,
    Array,
    Function,
    Class,
    /// Instance of a named host class, or of any class if `None`.
    Instance(Option<String>),
    Generator,
    /// Coroutine thread (Quirrel/Squirrel `thread` value).
    Thread,
    UserData,
    WeakRef,
    Any,
}

impl ValueType {
    /// Heap values the VM reference-counts (and cycle-collects).
    /// Scalars (`null`/`bool`/`integer`/`float`) live in the stack
    /// slot itself and never touch the GC budget.
    pub fn is_refcounted(&self) -> bool {
        matches!(
            self,
            Self::String
                | Self::Table
                | Self::Array
                | Self::Function
                | Self::Class
                | Self::Instance(_)
                | Self::Generator
                | Self::Thread
                | Self::UserData
                | Self::WeakRef
        )
    }

    /// Can a value of `self` be passed where `want` is expected?
    /// Dynamic language, conservative host: exact tag, `integer`
    /// widening to `float`, a named instance satisfying a bare
    /// `instance`, and anything satisfying `any`. Nothing else —
    /// in particular `null` does not silently satisfy `string`.
    pub fn assignable_to(&self, want: &ValueType) -> bool {
        match want {
            ValueType::Any => true,
            ValueType::Float => matches!(self, ValueType::Float | ValueType::Integer),
            ValueType::Instance(None) => matches!(self, ValueType::Instance(_)),
            _ => self == want,
        }
    }
}

impl fmt::Display for ValueType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Null => f.write_str("null"),
            Self::Bool => f.write_str("bool"),
            Self::Integer => f.write_str("integer"),
            Self::Float => f.write_str("float"),
            Self::String => f.write_str("string"),
            Self::Table => f.write_str("table"),
            Self::Array => f.write_str("array"),
            Self::Function => f.write_str("function"),
            Self::Class => f.write_str("class"),
            Self::Instance(None) => f.write_str("instance"),
            Self::Instance(Some(name)) => f.write_str(name),
            Self::Generator => f.write_str("generator"),
            Self::Thread => f.write_str("thread"),
            Self::UserData => f.write_str("userdata"),
            Self::WeakRef => f.write_str("weakref"),
            Self::Any => f.write_str("any"),
        }
    }
}

impl FromStr for ValueType {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self> {
        let s = s.trim();
        Ok(match s {
            "null" => Self::Null,
            "bool" => Self::Bool,
            "integer" | "int" => Self::Integer,
            "float" => Self::Float,
            "string" => Self::String,
            "table" => Self::Table,
            "array" => Self::Array,
            "function" => Self::Function,
            "class" => Self::Class,
            "instance" => Self::Instance(None),
            "generator" => Self::Generator,
            "thread" => Self::Thread,
            "userdata" => Self::UserData,
            "weakref" => Self::WeakRef,
            "any" => Self::Any,
            name if is_class_name(name) && !is_reserved(name) => {
                Self::Instance(Some(name.to_string()))
            }
            other => {
                return Err(Error::Binding(format!(
                    "invalid type name `{other}` (built-in tag or Capitalised host class)"
                )))
            }
        })
    }
}

/// A plain function returns a value; a generator function yields a
/// stream of values (its `returns` is the yielded type) and holds
/// its stack frame alive between resumes. The registry keeps the
/// two apart because their budget accounting differs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FunctionKind {
    Plain,
    Generator,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signature {
    pub name: String,
    pub kind: FunctionKind,
    pub params: Vec<ValueType>,
    pub returns: ValueType,
}

impl Signature {
    pub fn new(
        name: &str,
        kind: FunctionKind,
        params: Vec<ValueType>,
        returns: ValueType,
    ) -> Result<Self> {
        if !is_ident(name) || is_reserved(name) {
            return Err(Error::Binding(format!("invalid function name `{name}`")));
        }
        Ok(Self { name: name.to_string(), kind, params, returns })
    }

    pub fn check_args(&self, args: &[ValueType]) -> Result<()> {
        let ok = args.len() == self.params.len()
            && args.iter().zip(&self.params).all(|(a, p)| a.assignable_to(p));
        if ok {
            Ok(())
        } else {
            Err(Error::SignatureMismatch {
                function: self.name.clone(),
                expected: self.to_string(),
                got: format!(
                    "({})",
                    args.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(", ")
                ),
            })
        }
    }

    /// Host classes this signature mentions (must be registered).
    pub fn referenced_classes(&self) -> Vec<&str> {
        self.params
            .iter()
            .chain(std::iter::once(&self.returns))
            .filter_map(|t| match t {
                ValueType::Instance(Some(name)) => Some(name.as_str()),
                _ => None,
            })
            .collect()
    }
}

impl fmt::Display for Signature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.kind == FunctionKind::Generator {
            f.write_str("generator ")?;
        }
        write!(
            f,
            "function {}({}) -> {}",
            self.name,
            self.params.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(", "),
            self.returns
        )
    }
}

impl FromStr for Signature {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self> {
        let mut rest = s.trim();
        let kind = match rest.strip_prefix("generator ") {
            Some(r) => {
                rest = r.trim_start();
                FunctionKind::Generator
            }
            None => FunctionKind::Plain,
        };
        let rest = rest.strip_prefix("function ").unwrap_or(rest).trim();
        let (head, returns) = match rest.split_once("->") {
            Some((h, r)) => (h.trim(), r.trim().parse()?),
            None => (rest, ValueType::Null),
        };
        let open = head
            .find('(')
            .ok_or_else(|| Error::Binding(format!("bad signature `{s}`")))?;
        if !head.ends_with(')') {
            return Err(Error::Binding(format!("bad signature `{s}`")));
        }
        let name = head[..open].trim();
        let inner = head[open + 1..head.len() - 1].trim();
        let params = if inner.is_empty() {
            Vec::new()
        } else {
            inner.split(',').map(|p| p.trim().parse()).collect::<Result<Vec<_>>>()?
        };
        Signature::new(name, kind, params, returns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dynamic_tags_and_assignability() {
        assert_eq!("int".parse::<ValueType>().unwrap(), ValueType::Integer);
        assert_eq!(
            "Transform".parse::<ValueType>().unwrap(),
            ValueType::Instance(Some("Transform".into()))
        );
        assert!("transform".parse::<ValueType>().is_err()); // lowercase unknown tag
        assert!(ValueType::Integer.assignable_to(&ValueType::Float));
        assert!(!ValueType::Float.assignable_to(&ValueType::Integer));
        assert!(!ValueType::Null.assignable_to(&ValueType::String));
        assert!(ValueType::Table.assignable_to(&ValueType::Any));
        assert!(!ValueType::Any.assignable_to(&ValueType::Table));
        let inst = ValueType::Instance(Some("Transform".into()));
        assert!(inst.assignable_to(&ValueType::Instance(None)));
        assert!(!ValueType::Instance(None).assignable_to(&inst));
        assert!(ValueType::Table.is_refcounted());
        assert!(!ValueType::Integer.is_refcounted());
    }

    #[test]
    fn signatures_plain_and_generator() {
        let log: Signature = "function log(string)".parse().unwrap();
        assert_eq!(log.to_string(), "function log(string) -> null");
        log.check_args(&[ValueType::String]).unwrap();
        assert!(log.check_args(&[ValueType::Null]).is_err());

        let patrol: Signature = "generator function patrol(Transform) -> table".parse().unwrap();
        assert_eq!(patrol.kind, FunctionKind::Generator);
        assert_eq!(patrol.to_string(), "generator function patrol(Transform) -> table");
        assert_eq!(patrol.referenced_classes(), vec!["Transform"]);
        assert_ne!(log.kind, patrol.kind);

        assert!("function yield()".parse::<Signature>().is_err()); // reserved
        assert!("function class()".parse::<Signature>().is_err());
        assert!("function f(bogus)".parse::<Signature>().is_err());
    }
}
