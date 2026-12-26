//! Binding registry: everything a Quirrel script may name.
//!
//! Scripts get no ambient access. A host function, generator
//! function, or class exists for them only if registered here, and
//! functions/classes share one root namespace (as they do in the
//! VM's root table), so a class may not shadow a function.
//! Host classes carry typed fields, method signatures, an optional
//! constructor signature, and an optional registered base class
//! (Quirrel `class B extends A`).

use crate::error::{Error, Result};
use crate::manifest::ScriptManifest;
use crate::value::{is_class_name, is_ident, is_reserved, FunctionKind, Signature, ValueType};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostClass {
    pub name: String,
    pub base: Option<String>,
    pub fields: Vec<(String, ValueType)>,
    pub methods: Vec<Signature>,
    /// Constructor parameter types (`None` = not constructible
    /// from script; instances come from the host only).
    pub constructor: Option<Vec<ValueType>>,
}

impl HostClass {
    pub fn method(&self, name: &str) -> Option<&Signature> {
        self.methods.iter().find(|m| m.name == name)
    }
}

#[derive(Debug, Default, Clone)]
pub struct BindingRegistry {
    functions: BTreeMap<String, Signature>,
    classes: BTreeMap<String, HostClass>,
}

impl BindingRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    fn check_referenced_classes(&self, sig: &Signature) -> Result<()> {
        for class in sig.referenced_classes() {
            if !self.classes.contains_key(class) {
                return Err(Error::UnknownClass(class.to_string()));
            }
        }
        Ok(())
    }

    /// Register a plain host function. Generator signatures are
    /// refused here (and vice versa) so budget accounting can
    /// never confuse a yielding frame with a returning one.
    pub fn register_function(&mut self, sig: Signature) -> Result<()> {
        if sig.kind != FunctionKind::Plain {
            return Err(Error::Binding(format!(
                "`{}` is a generator function; use register_generator",
                sig.name
            )));
        }
        self.insert_function(sig)
    }

    pub fn register_generator(&mut self, sig: Signature) -> Result<()> {
        if sig.kind != FunctionKind::Generator {
            return Err(Error::Binding(format!(
                "`{}` is not a generator function; use register_function",
                sig.name
            )));
        }
        self.insert_function(sig)
    }

    fn insert_function(&mut self, sig: Signature) -> Result<()> {
        self.check_referenced_classes(&sig)?;
        if self.functions.contains_key(&sig.name) || self.classes.contains_key(&sig.name) {
            return Err(Error::Duplicate(sig.name.clone()));
        }
        self.functions.insert(sig.name.clone(), sig);
        Ok(())
    }

    pub fn register_class(&mut self, class: HostClass) -> Result<()> {
        if !is_class_name(&class.name) || is_reserved(&class.name) {
            return Err(Error::Binding(format!(
                "invalid host class name `{}` (Capitalised, not reserved)",
                class.name
            )));
        }
        if let Some(base) = &class.base {
            if base == &class.name {
                return Err(Error::Binding(format!("class `{}` cannot extend itself", class.name)));
            }
            if !self.classes.contains_key(base) {
                return Err(Error::UnknownClass(base.clone()));
            }
        }
        let mut field_names = std::collections::BTreeSet::new();
        for (field, _ty) in &class.fields {
            if !is_ident(field) || is_reserved(field) || !field_names.insert(field.clone()) {
                return Err(Error::Binding(format!(
                    "invalid/duplicate field `{field}` on `{}`",
                    class.name
                )));
            }
        }
        let mut method_names = std::collections::BTreeSet::new();
        for method in &class.methods {
            if !method_names.insert(method.name.clone()) {
                return Err(Error::Duplicate(format!("{}.{}", class.name, method.name)));
            }
            if field_names.contains(&method.name) {
                return Err(Error::Binding(format!(
                    "`{}.{}` is both a field and a method",
                    class.name, method.name
                )));
            }
            // A method may reference its own class (self-returning).
            for referenced in method.referenced_classes() {
                if referenced != class.name && !self.classes.contains_key(referenced) {
                    return Err(Error::UnknownClass(referenced.to_string()));
                }
            }
        }
        if self.classes.contains_key(&class.name) || self.functions.contains_key(&class.name) {
            return Err(Error::Duplicate(class.name.clone()));
        }
        self.classes.insert(class.name.clone(), class);
        Ok(())
    }

    pub fn function(&self, name: &str) -> Option<&Signature> {
        self.functions.get(name)
    }
    pub fn host_class(&self, name: &str) -> Option<&HostClass> {
        self.classes.get(name)
    }
    pub fn function_count(&self) -> usize {
        self.functions.len()
    }
    pub fn class_count(&self) -> usize {
        self.classes.len()
    }

    /// Check one script-side call; returns the declared result type
    /// (for a generator, the yielded type).
    pub fn check_call(&self, name: &str, args: &[ValueType]) -> Result<ValueType> {
        let sig = self
            .functions
            .get(name)
            .ok_or_else(|| Error::UnknownFunction(name.to_string()))?;
        sig.check_args(args)?;
        Ok(sig.returns.clone())
    }

    /// Check a method call on a host class, walking `extends`
    /// bases so an inherited method resolves on the subclass.
    pub fn check_method_call(
        &self,
        class: &str,
        method: &str,
        args: &[ValueType],
    ) -> Result<ValueType> {
        let mut current = Some(class);
        while let Some(name) = current {
            let host = self
                .classes
                .get(name)
                .ok_or_else(|| Error::UnknownClass(name.to_string()))?;
            if let Some(sig) = host.method(method) {
                sig.check_args(args)?;
                return Ok(sig.returns.clone());
            }
            current = host.base.as_deref();
        }
        Err(Error::UnknownFunction(format!("{class}.{method}")))
    }

    /// Every import/class a manifest declares must exist with an
    /// identical signature (kind and return/yield type included)
    /// before compilation is queued.
    pub fn check_manifest(&self, manifest: &ScriptManifest) -> Result<()> {
        for class in &manifest.classes {
            if !self.classes.contains_key(class) {
                return Err(Error::UnknownClass(class.clone()));
            }
        }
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
        r.register_class(HostClass {
            name: "Transform".into(),
            base: None,
            fields: vec![("position".into(), ValueType::Table)],
            methods: vec!["function move_to(table) -> null".parse().unwrap()],
            constructor: Some(vec![ValueType::Table]),
        })
        .unwrap();
        r.register_class(HostClass {
            name: "AnimatedTransform".into(),
            base: Some("Transform".into()),
            fields: vec![],
            methods: vec![],
            constructor: None,
        })
        .unwrap();
        r.register_function("function log(string)".parse().unwrap()).unwrap();
        r.register_generator("generator function patrol(Transform) -> table".parse().unwrap())
            .unwrap();
        r
    }

    #[test]
    fn registration_rules() {
        let mut r = registry();
        assert_eq!(r.function_count(), 2);
        assert_eq!(r.class_count(), 2);
        // Duplicate, kind confusion, unknown class, root-namespace clash.
        assert!(r.register_function("function log(string)".parse().unwrap()).is_err());
        assert!(r
            .register_function("generator function g() -> integer".parse().unwrap())
            .is_err());
        assert!(r.register_generator("function h()".parse().unwrap()).is_err());
        assert!(matches!(
            r.register_function("function f(Nope)".parse().unwrap()),
            Err(Error::UnknownClass(_))
        ));
        assert!(r
            .register_class(HostClass {
                name: "log".into(),
                base: None,
                fields: vec![],
                methods: vec![],
                constructor: None,
            })
            .is_err());
        // Unknown base class.
        assert!(r
            .register_class(HostClass {
                name: "Orphan".into(),
                base: Some("Missing".into()),
                fields: vec![],
                methods: vec![],
                constructor: None,
            })
            .is_err());
    }

    #[test]
    fn calls_and_manifest() {
        let r = registry();
        assert_eq!(r.check_call("log", &[ValueType::String]).unwrap(), ValueType::Null);
        assert_eq!(
            r.check_call("patrol", &[ValueType::Instance(Some("Transform".into()))]).unwrap(),
            ValueType::Table
        );
        assert!(matches!(r.check_call("exec", &[]), Err(Error::UnknownFunction(_))));
        assert!(r.check_call("log", &[ValueType::Integer]).is_err());
        // Inherited method resolves through `extends`.
        assert_eq!(
            r.check_method_call("AnimatedTransform", "move_to", &[ValueType::Table]).unwrap(),
            ValueType::Null
        );
        assert!(r.check_method_call("Transform", "teleport", &[]).is_err());

        let ok = ScriptManifest::parse(
            "name = m\nversion = 0.1.0\nclasses = Transform\n\
             imports = function log(string), generator function patrol(Transform) -> table\n",
        )
        .unwrap();
        r.check_manifest(&ok).unwrap();
        // Plain-vs-generator kind mismatch is a signature mismatch.
        let bad = ScriptManifest::parse(
            "name = m\nversion = 0.1.0\nimports = function patrol(Transform) -> table\n",
        )
        .unwrap();
        assert!(matches!(r.check_manifest(&bad), Err(Error::SignatureMismatch { .. })));
        let missing = ScriptManifest::parse("name = m\nversion = 0.1.0\nclasses = Nope\n").unwrap();
        assert!(matches!(r.check_manifest(&missing), Err(Error::UnknownClass(_))));
    }
}
