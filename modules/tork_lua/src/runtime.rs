//! Real Lua 5.4 runtime (feature `lua`), via the `mlua` crate with
//! vendored Lua sources. Compiled only when the feature is on; the
//! rest of the crate has zero dependencies.

use crate::binding::BindingRegistry;
use crate::error::{Error, Result};
use crate::limits::SandboxLimits;
use crate::manifest::ScriptManifest;
use crate::sandbox::REMOVED_GLOBALS;
use crate::value::ScriptValue;
use mlua::{HookTriggers, Lua, LuaOptions, MultiValue, StdLib, Table, Value, VmState};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

pub struct LuaRuntime {
    lua: Lua,
    limits: SandboxLimits,
    registry: BindingRegistry,
    registered: BTreeSet<String>,
    instructions: Arc<AtomicU64>,
    instruction_exceeded: Arc<AtomicBool>,
}

impl LuaRuntime {
    /// Create a sandboxed VM: only `table`/`string`/`math`/`utf8`/
    /// `coroutine` standard libraries are loaded (`os`, `io`,
    /// `package`, `debug` never are), dangerous base globals are
    /// removed, and memory + instruction limits are armed.
    pub fn new(registry: BindingRegistry, limits: SandboxLimits) -> Result<Self> {
        limits.validate()?;
        let libs = StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8 | StdLib::COROUTINE;
        let lua = Lua::new_with(libs, LuaOptions::default()).map_err(|e| map_error(e, &limits, false))?;
        lua.set_memory_limit(limits.memory_bytes)
            .map_err(|e| map_error(e, &limits, false))?;

        let globals = lua.globals();
        for name in REMOVED_GLOBALS {
            globals
                .set(*name, Value::Nil)
                .map_err(|e| map_error(e, &limits, false))?;
        }
        // Defence in depth: never hand out a VM where a denied
        // library survived (e.g. if a future mlua changes defaults).
        for name in crate::sandbox::DENIED_LIBRARIES {
            let v: Value = globals.get(*name).map_err(|e| map_error(e, &limits, false))?;
            if !matches!(v, Value::Nil) {
                return Err(Error::Runtime(format!(
                    "sandbox failure: `{name}` global is present after setup"
                )));
            }
        }

        let instructions = Arc::new(AtomicU64::new(0));
        let instruction_exceeded = Arc::new(AtomicBool::new(false));
        {
            let counter = Arc::clone(&instructions);
            let exceeded = Arc::clone(&instruction_exceeded);
            let interval = limits.hook_interval as u64;
            let max = limits.max_instructions;
            lua.set_hook(
                HookTriggers::new().every_nth_instruction(limits.hook_interval),
                move |_lua, _debug| {
                    let total = counter.fetch_add(interval, Ordering::Relaxed) + interval;
                    if total > max {
                        exceeded.store(true, Ordering::Relaxed);
                        return Err(mlua::Error::RuntimeError(
                            "tork_lua instruction limit exceeded".into(),
                        ));
                    }
                    Ok(VmState::Continue)
                },
            );
        }

        Ok(Self {
            lua,
            limits,
            registry,
            registered: BTreeSet::new(),
            instructions,
            instruction_exceeded,
        })
    }

    pub fn limits(&self) -> SandboxLimits {
        self.limits
    }

    pub fn used_memory(&self) -> usize {
        self.lua.used_memory()
    }

    pub fn has_global(&self, name: &str) -> bool {
        matches!(self.lua.globals().get::<Value>(name), Ok(v) if !matches!(v, Value::Nil))
    }

    pub fn registered_functions(&self) -> impl Iterator<Item = &str> {
        self.registered.iter().map(String::as_str)
    }

    /// Register the implementation of a previously *declared* host
    /// function. Undeclared (non-whitelisted) names, duplicates, and
    /// reserved names are errors — this is the only way scripts gain
    /// host capabilities.
    pub fn register_host_function<F>(&mut self, name: &str, func: F) -> Result<()>
    where
        F: Fn(&[ScriptValue]) -> std::result::Result<ScriptValue, String> + 'static,
    {
        let binding = self.registry.get(name).cloned().ok_or_else(|| {
            Error::Binding(format!(
                "host function `{name}` is not declared in the whitelist registry"
            ))
        })?;
        if self.registered.contains(name) {
            return Err(Error::Binding(format!(
                "host function `{name}` is already registered"
            )));
        }
        let limits = self.limits;
        let lua_func = self
            .lua
            .create_function(move |lua, args: MultiValue| {
                binding
                    .check_arity(args.len())
                    .map_err(|e| mlua::Error::RuntimeError(e.to_string()))?;
                let mut converted = Vec::with_capacity(args.len());
                for arg in args {
                    converted.push(
                        from_lua(arg, &limits, 0)
                            .map_err(|e| mlua::Error::RuntimeError(e.to_string()))?,
                    );
                }
                let out = func(&converted).map_err(mlua::Error::RuntimeError)?;
                to_lua(lua, &out, &limits, 0)
                    .map_err(|e| mlua::Error::RuntimeError(e.to_string()))
            })
            .map_err(|e| self.map(e))?;
        self.lua
            .globals()
            .set(name, lua_func)
            .map_err(|e| self.map(e))?;
        self.registered.insert(name.to_string());
        Ok(())
    }

    /// Validate a manifest against the whitelist *and* require every
    /// imported host function to actually be registered, then load
    /// the entry source. Call once per source file in
    /// `manifest.sources` order via [`Self::load_script`] if a module
    /// has several files; this helper covers the common entry-only
    /// case and performs the import check either way when called
    /// with the entry source.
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
        self.load_script(&manifest.entry, entry_source)
    }

    /// Compile and run a script chunk (text source only; precompiled
    /// bytecode is rejected). Top-level code runs under the same
    /// instruction/memory limits as calls.
    pub fn load_script(&mut self, chunk_name: &str, source: &str) -> Result<()> {
        self.check_source(source)?;
        self.reset_budget();
        self.lua
            .load(source)
            .set_name(chunk_name)
            .exec()
            .map_err(|e| self.map(e))
    }

    /// Evaluate a chunk and convert its single return value.
    pub fn eval(&mut self, chunk_name: &str, source: &str) -> Result<ScriptValue> {
        self.check_source(source)?;
        self.reset_budget();
        let value: Value = self
            .lua
            .load(source)
            .set_name(chunk_name)
            .eval()
            .map_err(|e| self.map(e))?;
        from_lua(value, &self.limits, 0)
    }

    /// Call a global script function with typed arguments. Scripts
    /// return one value; return a table for multiple results.
    pub fn call(&mut self, function: &str, args: &[ScriptValue]) -> Result<ScriptValue> {
        if args.len() > self.limits.max_args {
            return Err(Error::Arity {
                name: function.to_string(),
                expected: format!("<={}", self.limits.max_args),
                got: args.len(),
            });
        }
        let value: Value = self
            .lua
            .globals()
            .get(function)
            .map_err(|e| self.map(e))?;
        let func = match value {
            Value::Nil => return Err(Error::UnknownFunction(function.to_string())),
            Value::Function(f) => f,
            other => {
                return Err(Error::Runtime(format!(
                    "global `{function}` is a {}, not a function",
                    other.type_name()
                )))
            }
        };
        let mut lua_args = Vec::with_capacity(args.len());
        for arg in args {
            lua_args.push(to_lua(&self.lua, arg, &self.limits, 0)?);
        }
        self.reset_budget();
        let out: Value = func
            .call(MultiValue::from_iter(lua_args))
            .map_err(|e| self.map(e))?;
        from_lua(out, &self.limits, 0)
    }

    fn check_source(&self, source: &str) -> Result<()> {
        if source.len() > self.limits.max_source_bytes {
            return Err(Error::Source(format!(
                "source is {} bytes, limit is {}",
                source.len(),
                self.limits.max_source_bytes
            )));
        }
        if source.as_bytes().first() == Some(&0x1b) {
            return Err(Error::Source(
                "precompiled Lua bytecode is not accepted; text source only".into(),
            ));
        }
        Ok(())
    }

    fn reset_budget(&self) {
        self.instructions.store(0, Ordering::Relaxed);
        self.instruction_exceeded.store(false, Ordering::Relaxed);
    }

    fn map(&self, e: mlua::Error) -> Error {
        map_error(e, &self.limits, self.instruction_exceeded.load(Ordering::Relaxed))
    }
}

fn map_error(e: mlua::Error, limits: &SandboxLimits, instruction_exceeded: bool) -> Error {
    if instruction_exceeded {
        return Error::InstructionLimit { limit: limits.max_instructions };
    }
    match e {
        mlua::Error::MemoryError(_) => Error::MemoryLimit { limit_bytes: limits.memory_bytes },
        mlua::Error::SyntaxError { message, .. } => Error::Syntax(message),
        other => {
            let msg = other.to_string();
            if msg.contains("not enough memory") || msg.contains("memory") && msg.contains("limit") {
                Error::MemoryLimit { limit_bytes: limits.memory_bytes }
            } else {
                Error::Runtime(msg)
            }
        }
    }
}

fn to_lua(lua: &Lua, value: &ScriptValue, limits: &SandboxLimits, depth: usize) -> Result<Value> {
    if depth > limits.max_table_depth {
        return Err(Error::Conversion("table nesting too deep".into()));
    }
    Ok(match value {
        ScriptValue::Nil => Value::Nil,
        ScriptValue::Bool(b) => Value::Boolean(*b),
        ScriptValue::Integer(i) => Value::Integer(*i),
        ScriptValue::Number(n) => Value::Number(*n),
        ScriptValue::String(s) => {
            if s.len() > limits.max_string_bytes {
                return Err(Error::Conversion(format!(
                    "string is {} bytes, limit is {}",
                    s.len(),
                    limits.max_string_bytes
                )));
            }
            Value::String(
                lua.create_string(s)
                    .map_err(|e| map_error(e, limits, false))?,
            )
        }
        ScriptValue::List(items) => {
            check_entries(items.len(), limits)?;
            let table = lua.create_table().map_err(|e| map_error(e, limits, false))?;
            for (i, item) in items.iter().enumerate() {
                table
                    .set(i as i64 + 1, to_lua(lua, item, limits, depth + 1)?)
                    .map_err(|e| map_error(e, limits, false))?;
            }
            Value::Table(table)
        }
        ScriptValue::Table(entries) => {
            check_entries(entries.len(), limits)?;
            let table = lua.create_table().map_err(|e| map_error(e, limits, false))?;
            for (k, v) in entries {
                table
                    .set(k.as_str(), to_lua(lua, v, limits, depth + 1)?)
                    .map_err(|e| map_error(e, limits, false))?;
            }
            Value::Table(table)
        }
    })
}

fn check_entries(len: usize, limits: &SandboxLimits) -> Result<()> {
    if len > limits.max_table_entries {
        Err(Error::Conversion(format!(
            "table has {len} entries, limit is {}",
            limits.max_table_entries
        )))
    } else {
        Ok(())
    }
}

fn from_lua(value: Value, limits: &SandboxLimits, depth: usize) -> Result<ScriptValue> {
    if depth > limits.max_table_depth {
        return Err(Error::Conversion(
            "table nesting too deep (cyclic table?)".into(),
        ));
    }
    Ok(match value {
        Value::Nil => ScriptValue::Nil,
        Value::Boolean(b) => ScriptValue::Bool(b),
        Value::Integer(i) => ScriptValue::Integer(i),
        Value::Number(n) => ScriptValue::Number(n),
        Value::String(s) => {
            let bytes = s.as_bytes();
            if bytes.len() > limits.max_string_bytes {
                return Err(Error::Conversion(format!(
                    "string is {} bytes, limit is {}",
                    bytes.len(),
                    limits.max_string_bytes
                )));
            }
            ScriptValue::String(String::from_utf8(bytes.to_vec()).map_err(|_| {
                Error::Conversion("Lua string is not valid UTF-8".into())
            })?)
        }
        Value::Table(table) => table_from_lua(table, limits, depth)?,
        other => {
            return Err(Error::Conversion(format!(
                "Lua {} values cannot cross into the host; return nil/boolean/integer/number/string/table",
                other.type_name()
            )))
        }
    })
}

fn table_from_lua(table: Table, limits: &SandboxLimits, depth: usize) -> Result<ScriptValue> {
    let mut sequence: Vec<(i64, ScriptValue)> = Vec::new();
    let mut named: Vec<(String, ScriptValue)> = Vec::new();
    for pair in table.pairs::<Value, Value>() {
        let (k, v) = pair.map_err(|e| map_error(e, limits, false))?;
        if sequence.len() + named.len() >= limits.max_table_entries {
            return Err(Error::Conversion(format!(
                "table exceeds {} entries",
                limits.max_table_entries
            )));
        }
        match k {
            Value::Integer(i) => sequence.push((i, from_lua(v, limits, depth + 1)?)),
            Value::String(s) => {
                let key = String::from_utf8(s.as_bytes().to_vec()).map_err(|_| {
                    Error::Conversion("table key is not valid UTF-8".into())
                })?;
                named.push((key, from_lua(v, limits, depth + 1)?));
            }
            other => {
                return Err(Error::Conversion(format!(
                    "table key of type {} cannot cross into the host (integer or string keys only)",
                    other.type_name()
                )))
            }
        }
    }
    if !sequence.is_empty() && !named.is_empty() {
        return Err(Error::Conversion(
            "mixed sequence/string-key table cannot cross into the host".into(),
        ));
    }
    if !sequence.is_empty() {
        sequence.sort_by_key(|(i, _)| *i);
        for (idx, (key, _)) in sequence.iter().enumerate() {
            if *key != idx as i64 + 1 {
                return Err(Error::Conversion(
                    "sparse/non-1-based sequence table cannot cross into the host".into(),
                ));
            }
        }
        return Ok(ScriptValue::List(
            sequence.into_iter().map(|(_, v)| v).collect(),
        ));
    }
    named.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(ScriptValue::Table(named))
}
