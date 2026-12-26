use crate::binding::BindingRegistry;
use crate::error::{Error, Result};
use crate::limits::SandboxLimits;
use crate::manifest::ScriptManifest;
use crate::value::ScriptValue;
#[cfg(feature = "lua")]
use crate::runtime::LuaRuntime;
use std::collections::BTreeSet;

/// Facade used by the engine. With the `lua` feature off it still
/// validates manifests, whitelist declarations, and registrations
/// (tooling/editor use, zero dependencies), but every execution
/// entry point returns [`Error::FeatureDisabled`] — never a silent
/// stub success. With the feature on it owns a real sandboxed
/// Lua 5.4 VM.
pub struct ScriptHost {
    registry: BindingRegistry,
    limits: SandboxLimits,
    registered: BTreeSet<String>,
    #[cfg(feature = "lua")]
    runtime: LuaRuntime,
}

impl ScriptHost {
    pub fn new(registry: BindingRegistry, limits: SandboxLimits) -> Result<Self> {
        limits.validate()?;
        #[cfg(feature = "lua")]
        let runtime = LuaRuntime::new(registry.clone(), limits)?;
        Ok(Self {
            registry,
            limits,
            registered: BTreeSet::new(),
            #[cfg(feature = "lua")]
            runtime,
        })
    }

    pub fn registry(&self) -> &BindingRegistry {
        &self.registry
    }

    pub fn limits(&self) -> SandboxLimits {
        self.limits
    }

    /// Whether a real Lua interpreter is linked in this build.
    pub const fn lua_enabled() -> bool {
        cfg!(feature = "lua")
    }

    pub fn register_host_function<F>(&mut self, name: &str, func: F) -> Result<()>
    where
        F: Fn(&[ScriptValue]) -> std::result::Result<ScriptValue, String> + 'static,
    {
        if !self.registry.contains(name) {
            return Err(Error::Binding(format!(
                "host function `{name}` is not declared in the whitelist registry"
            )));
        }
        if self.registered.contains(name) {
            return Err(Error::Binding(format!(
                "host function `{name}` is already registered"
            )));
        }
        #[cfg(feature = "lua")]
        self.runtime.register_host_function(name, func)?;
        #[cfg(not(feature = "lua"))]
        let _ = func;
        self.registered.insert(name.to_string());
        Ok(())
    }

    /// Validate manifest imports against whitelist + registrations,
    /// then load the entry source.
    pub fn load_manifest_entry(&mut self, manifest: &ScriptManifest, entry_source: &str) -> Result<()> {
        self.registry
            .verify_imports(manifest.imports.iter().map(String::as_str))?;
        for imp in &manifest.imports {
            if !self.registered.contains(imp) {
                return Err(Error::Binding(format!(
                    "script imports host function `{imp}` but no implementation is registered"
                )));
            }
        }
        #[cfg(feature = "lua")]
        {
            self.runtime.load_script(&manifest.entry, entry_source)
        }
        #[cfg(not(feature = "lua"))]
        {
            let _ = entry_source;
            Err(Error::FeatureDisabled)
        }
    }

    pub fn load_script(&mut self, chunk_name: &str, source: &str) -> Result<()> {
        #[cfg(feature = "lua")]
        {
            self.runtime.load_script(chunk_name, source)
        }
        #[cfg(not(feature = "lua"))]
        {
            let _ = (chunk_name, source);
            Err(Error::FeatureDisabled)
        }
    }

    pub fn eval(&mut self, chunk_name: &str, source: &str) -> Result<ScriptValue> {
        #[cfg(feature = "lua")]
        {
            self.runtime.eval(chunk_name, source)
        }
        #[cfg(not(feature = "lua"))]
        {
            let _ = (chunk_name, source);
            Err(Error::FeatureDisabled)
        }
    }

    pub fn call(&mut self, function: &str, args: &[ScriptValue]) -> Result<ScriptValue> {
        #[cfg(feature = "lua")]
        {
            self.runtime.call(function, args)
        }
        #[cfg(not(feature = "lua"))]
        {
            let _ = (function, args);
            Err(Error::FeatureDisabled)
        }
    }

    pub fn has_global(&self, name: &str) -> bool {
        #[cfg(feature = "lua")]
        {
            self.runtime.has_global(name)
        }
        #[cfg(not(feature = "lua"))]
        {
            let _ = name;
            false
        }
    }
}
