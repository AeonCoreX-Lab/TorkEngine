use crate::error::{Error, Result};
use crate::sandbox::{is_ident, is_reserved};
use std::collections::BTreeMap;

/// Declaration of one host function a script may call. This is the
/// whitelist: a function exists for scripts only if it is declared
/// here *and* an implementation is registered with the runtime.
/// Declaration and implementation are separate so a manifest can be
/// validated (feature off, editor, tooling) without linking Lua.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostBinding {
    pub name: String,
    /// Accepted argument count range (inclusive). `max_args: None`
    /// means variadic up to the sandbox `max_args` limit.
    pub min_args: usize,
    pub max_args: Option<usize>,
    pub description: String,
}

impl HostBinding {
    pub fn new(name: &str, min_args: usize, max_args: Option<usize>) -> Result<Self> {
        if !is_ident(name) {
            return Err(Error::Binding(format!("invalid host function name `{name}`")));
        }
        if is_reserved(name) {
            return Err(Error::Binding(format!(
                "host function name `{name}` is reserved (sandbox/base library)"
            )));
        }
        if let Some(max) = max_args {
            if max < min_args {
                return Err(Error::Binding(format!(
                    "host function `{name}`: max_args {max} < min_args {min_args}"
                )));
            }
        }
        Ok(Self {
            name: name.to_string(),
            min_args,
            max_args,
            description: String::new(),
        })
    }

    pub fn exact(name: &str, args: usize) -> Result<Self> {
        Self::new(name, args, Some(args))
    }

    pub fn describe(mut self, description: &str) -> Self {
        self.description = description.to_string();
        self
    }

    pub fn check_arity(&self, got: usize) -> Result<()> {
        let ok = got >= self.min_args && self.max_args.is_none_or(|max| got <= max);
        if ok {
            Ok(())
        } else {
            Err(Error::Arity {
                name: self.name.clone(),
                expected: match self.max_args {
                    Some(max) if max == self.min_args => format!("{}", self.min_args),
                    Some(max) => format!("{}..={max}", self.min_args),
                    None => format!(">={}", self.min_args),
                },
                got,
            })
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct BindingRegistry {
    bindings: BTreeMap<String, HostBinding>,
}

impl BindingRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn declare(&mut self, binding: HostBinding) -> Result<()> {
        if self.bindings.contains_key(&binding.name) {
            return Err(Error::Binding(format!(
                "duplicate host function declaration `{}`",
                binding.name
            )));
        }
        self.bindings.insert(binding.name.clone(), binding);
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&HostBinding> {
        self.bindings.get(name)
    }

    pub fn contains(&self, name: &str) -> bool {
        self.bindings.contains_key(name)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.bindings.keys().map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.bindings.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bindings.is_empty()
    }

    /// Every name a manifest declares it imports must be whitelisted.
    pub fn verify_imports<'a>(&self, imports: impl IntoIterator<Item = &'a str>) -> Result<()> {
        for name in imports {
            if !self.contains(name) {
                return Err(Error::Binding(format!(
                    "script imports host function `{name}` which is not whitelisted"
                )));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whitelist_rules() {
        let mut reg = BindingRegistry::new();
        reg.declare(HostBinding::exact("log", 1).unwrap()).unwrap();
        assert!(reg.declare(HostBinding::exact("log", 1).unwrap()).is_err());
        assert!(HostBinding::exact("os", 0).is_err());
        assert!(HostBinding::exact("print", 1).is_err());
        assert!(HostBinding::exact("function", 0).is_err());
        assert!(reg.verify_imports(["log"]).is_ok());
        assert!(reg.verify_imports(["exec"]).is_err());
        let b = HostBinding::new("spawn", 1, Some(3)).unwrap();
        assert!(b.check_arity(2).is_ok());
        assert!(matches!(b.check_arity(4), Err(Error::Arity { .. })));
    }
}
