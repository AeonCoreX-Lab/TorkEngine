use crate::error::{Error, Result};
use std::fmt;
use std::str::FromStr;

/// Host-visible script types. `Custom` names a registered host type.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ScriptType {
    Void,
    Bool,
    Int,
    Float,
    String,
    Vec3,
    Entity,
    Custom(String),
}
impl ScriptType {
    /// Can a value of `self` be passed where `want` is expected?
    /// Only widening is implicit: int -> float. Everything else exact.
    pub fn assignable_to(&self, want: &ScriptType) -> bool {
        self == want || (*self == ScriptType::Int && *want == ScriptType::Float)
    }
}
impl fmt::Display for ScriptType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Void => f.write_str("void"),
            Self::Bool => f.write_str("bool"),
            Self::Int => f.write_str("int"),
            Self::Float => f.write_str("float"),
            Self::String => f.write_str("string"),
            Self::Vec3 => f.write_str("vec3"),
            Self::Entity => f.write_str("entity"),
            Self::Custom(n) => f.write_str(n),
        }
    }
}
impl FromStr for ScriptType {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self> {
        let s = s.trim();
        Ok(match s {
            "void" => Self::Void,
            "bool" => Self::Bool,
            "int" => Self::Int,
            "float" => Self::Float,
            "string" => Self::String,
            "vec3" => Self::Vec3,
            "entity" => Self::Entity,
            name if is_ident(name) => Self::Custom(name.to_string()),
            other => return Err(Error::Binding(format!("invalid type name `{other}`"))),
        })
    }
}

pub fn is_ident(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// `fn name(int, vec3) -> bool` — return type optional (defaults void).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signature {
    pub name: String,
    pub params: Vec<ScriptType>,
    pub returns: ScriptType,
}
impl Signature {
    pub fn new(name: &str, params: Vec<ScriptType>, returns: ScriptType) -> Result<Self> {
        if !is_ident(name) {
            return Err(Error::Binding(format!("invalid function name `{name}`")));
        }
        if params.contains(&ScriptType::Void) {
            return Err(Error::Binding(format!("`{name}`: void is not a parameter type")));
        }
        Ok(Self { name: name.to_string(), params, returns })
    }
    pub fn check_args(&self, args: &[ScriptType]) -> Result<()> {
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
}
impl fmt::Display for Signature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "fn {}({}) -> {}",
            self.name,
            self.params.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(", "),
            self.returns
        )
    }
}
impl FromStr for Signature {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self> {
        let s = s.trim().strip_prefix("fn ").unwrap_or(s.trim()).trim();
        let (head, returns) = match s.split_once("->") {
            Some((h, r)) => (h.trim(), r.trim().parse()?),
            None => (s, ScriptType::Void),
        };
        let open = head.find('(').ok_or_else(|| Error::Binding(format!("bad signature `{s}`")))?;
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
        Signature::new(name, params, returns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parse_and_check() {
        let sig: Signature = "fn spawn(entity, vec3) -> bool".parse().unwrap();
        assert_eq!(sig.to_string(), "fn spawn(entity, vec3) -> bool");
        sig.check_args(&[ScriptType::Entity, ScriptType::Vec3]).unwrap();
        assert!(sig.check_args(&[ScriptType::Int]).is_err());
        let widen: Signature = "set_speed(float)".parse().unwrap();
        widen.check_args(&[ScriptType::Int]).unwrap(); // int -> float
        assert!(widen.check_args(&[ScriptType::String]).is_err());
        assert!("fn 9bad()".parse::<Signature>().is_err());
        assert!("fn f(void)".parse::<Signature>().is_err());
    }
}
