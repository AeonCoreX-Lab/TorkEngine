use crate::error::{Error, Result};
use crate::manifest::ScriptManifest;
use crate::types::{is_ident, ScriptType, Signature};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostType {
    pub name: String,
    pub fields: Vec<(String, ScriptType)>,
}

/// Registry of everything scripts may call / name. Scripts get no
/// ambient access: a function or type exists for them only if the
/// host registered it here.
#[derive(Debug, Default, Clone)]
pub struct BindingRegistry {
    functions: BTreeMap<String, Signature>,
    types: BTreeMap<String, HostType>,
}

impl BindingRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_function(&mut self, sig: Signature) -> Result<()> {
        for t in sig.params.iter().chain(std::iter::once(&sig.returns)) {
            if let ScriptType::Custom(name) = t {
                if !self.types.contains_key(name) {
                    return Err(Error::UnknownType(name.clone()));
                }
            }
        }
        if self.functions.contains_key(&sig.name) {
            return Err(Error::Duplicate(sig.name.clone()));
        }
        self.functions.insert(sig.name.clone(), sig);
        Ok(())
    }

    pub fn register_type(&mut self, name: &str, fields: Vec<(String, ScriptType)>) -> Result<()> {
        if !is_ident(name) {
            return Err(Error::Binding(format!("invalid type name `{name}`")));
        }
        if matches!(name, "void" | "bool" | "int" | "float" | "string" | "vec3" | "entity") {
            return Err(Error::Binding(format!("`{name}` is a built-in type")));
        }
        let mut seen = std::collections::BTreeSet::new();
        for (field, ty) in &fields {
            if !is_ident(field) || !seen.insert(field.clone()) {
                return Err(Error::Binding(format!("invalid/duplicate field `{field}` on `{name}`")));
            }
            if *ty == ScriptType::Void {
                return Err(Error::Binding(format!("field `{field}` on `{name}` cannot be void")));
            }
        }
        if self.types.contains_key(name) {
            return Err(Error::Duplicate(name.to_string()));
        }
        self.types.insert(name.to_string(), HostType { name: name.to_string(), fields });
        Ok(())
    }

    pub fn function(&self, name: &str) -> Option<&Signature> {
        self.functions.get(name)
    }
    pub fn host_type(&self, name: &str) -> Option<&HostType> {
        self.types.get(name)
    }
    pub fn function_count(&self) -> usize {
        self.functions.len()
    }
    pub fn type_count(&self) -> usize {
        self.types.len()
    }

    /// Check one script-side call against the registered signature.
    pub fn check_call(&self, name: &str, args: &[ScriptType]) -> Result<ScriptType> {
        let sig = self
            .functions
            .get(name)
            .ok_or_else(|| Error::UnknownFunction(name.to_string()))?;
        sig.check_args(args)?;
        Ok(sig.returns.clone())
    }

    /// Every import a manifest declares must exist with an identical
    /// signature (return type included) before compilation is queued.
    pub fn check_manifest(&self, manifest: &ScriptManifest) -> Result<()> {
        for import in &manifest.imports {
            let registered = self
                .functions
                .get(&import.name)
                .ok_or_else(|| Error::UnknownFunction(import.name.clone()))?;
            if registered != import {
                return Err(Error::SignatureMismatch {
                    function: import.name.clone(),
                    expected: registered.to_string(),
                    got: import.to_string(),
                });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn registry() -> BindingRegistry {
        let mut r = BindingRegistry::new();
        r.register_type("Transform", vec![("position".into(), ScriptType::Vec3)]).unwrap();
        r.register_function("fn log(string)".parse().unwrap()).unwrap();
        r.register_function("fn spawn(entity, vec3) -> bool".parse().unwrap()).unwrap();
        r
    }
    #[test]
    fn registration_and_checks() {
        let mut r = registry();
        assert_eq!(r.function_count(), 2);
        assert!(r.register_function("fn log(string)".parse().unwrap()).is_err()); // duplicate
        assert!(r.register_function("fn f(Nope)".parse().unwrap()).is_err()); // unknown type
        assert!(r.register_type("int", vec![]).is_err()); // builtin shadow
        assert_eq!(r.check_call("spawn", &[ScriptType::Entity, ScriptType::Vec3]).unwrap(), ScriptType::Bool);
        assert!(matches!(r.check_call("exec", &[]), Err(Error::UnknownFunction(_))));
        assert!(r.check_call("log", &[ScriptType::Int]).is_err());
    }
    #[test]
    fn manifest_imports() {
        let r = registry();
        let ok = ScriptManifest::parse(
            "name = m\nversion = 0.1.0\nimports = fn log(string), fn spawn(entity, vec3) -> bool\n",
        )
        .unwrap();
        r.check_manifest(&ok).unwrap();
        let bad = ScriptManifest::parse("name = m\nversion = 0.1.0\nimports = fn spawn(entity) -> bool\n").unwrap();
        assert!(matches!(r.check_manifest(&bad), Err(Error::SignatureMismatch { .. })));
        let missing = ScriptManifest::parse("name = m\nversion = 0.1.0\nimports = fn teleport(entity)\n").unwrap();
        assert!(matches!(r.check_manifest(&missing), Err(Error::UnknownFunction(_))));
    }
}
