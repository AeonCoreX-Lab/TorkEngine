//! Native SDK boundary.
//!
//! The C ABI is declared in `native/tork_daslang.h` and
//! implemented by `native/tork_daslang_bridge.cpp` against the
//! real daslang SDK (pinned tag in the crate README,
//! BSD-3-Clause). There is no silent fallback: without the
//! `daslang-ffi` feature every entry point returns
//! `Error::FeatureDisabled`; with it, the SDK is built from the
//! pinned source and linked (see `build.rs` and
//! `.github/workflows/native-daslang.yml`). Interpreter mode is
//! the linked pipeline; AOT/JIT/Hybrid compile requests fail
//! explicitly in the bridge, never silently downgrade.

use crate::diagnostic::Diagnostic;
#[cfg(feature = "daslang-ffi")]
use crate::diagnostic::map_raw;
use crate::error::{Error, Result};
use crate::manifest::ScriptManifest;
use crate::mode::ExecutionMode;
use crate::sandbox::SandboxLimits;

/// True only when the native SDK tier is enabled and linked.
pub fn ffi_feature_enabled() -> bool {
    cfg!(feature = "daslang-ffi")
}

#[cfg(feature = "daslang-ffi")]
mod native {
    use std::ffi::{c_char, c_void};

    #[repr(C)]
    pub struct Limits {
        pub fuel: u64,
        pub max_time_ms: u64,
        pub max_memory_bytes: u64,
        pub max_call_depth: u32,
    }

    pub type DiagnosticFn = Option<extern "C" fn(*const c_char, *mut c_void)>;
    pub type HostFn = extern "C" fn(*mut c_void) -> i32;

    extern "C" {
        pub fn tork_daslang_create() -> *mut c_void;
        pub fn tork_daslang_destroy(host: *mut c_void);
        pub fn tork_daslang_register_function(
            host: *mut c_void,
            signature: *const c_char,
            func: HostFn,
            user_data: *mut c_void,
        ) -> i32;
        pub fn tork_daslang_compile(
            host: *mut c_void,
            entry_path: *const c_char,
            mode: i32,
            limits: *const Limits,
            on_diagnostic: DiagnosticFn,
            user_data: *mut c_void,
        ) -> i32;
        pub fn tork_daslang_call_int(
            host: *mut c_void,
            name: *const c_char,
            out: *mut i64,
        ) -> i32;
        pub fn tork_daslang_last_error(host: *mut c_void) -> *const c_char;
    }
}

/// A live daslang host with one compiled module. Only exists
/// with the `daslang-ffi` feature.
#[cfg(feature = "daslang-ffi")]
pub struct NativeHost {
    host: *mut std::ffi::c_void,
    limits: SandboxLimits,
}

#[cfg(feature = "daslang-ffi")]
unsafe impl Send for NativeHost {}

#[cfg(feature = "daslang-ffi")]
impl NativeHost {
    pub fn new(limits: SandboxLimits) -> Result<Self> {
        limits.validate()?;
        let host = unsafe { native::tork_daslang_create() };
        if host.is_null() {
            return Err(Error::Native("tork_daslang_create failed".into()));
        }
        Ok(NativeHost { host, limits })
    }

    fn last_error(&self) -> String {
        unsafe {
            let p = native::tork_daslang_last_error(self.host);
            if p.is_null() {
                return "unknown native error".into();
            }
            std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned()
        }
    }

    /// Register a host function callable from scripts as
    /// `def name() : int` after `require tork_host`. The
    /// signature text is the registry form
    /// (`fn name() -> int`); only the name is bound natively —
    /// argument/return checking stays with the binding registry.
    pub fn register_host_function(
        &mut self,
        signature: &str,
        func: extern "C" fn(*mut std::ffi::c_void) -> i32,
        user_data: *mut std::ffi::c_void,
    ) -> Result<()> {
        let sig = std::ffi::CString::new(signature)
            .map_err(|_| Error::Binding("signature contains NUL".into()))?;
        let rc = unsafe {
            native::tork_daslang_register_function(self.host, sig.as_ptr(), func, user_data)
        };
        if rc != 0 {
            return Err(Error::Native(format!(
                "register {signature} failed ({rc})"
            )));
        }
        Ok(())
    }

    /// Compile the manifest entry file (interpreter mode) and
    /// simulate it so exported functions can be called.
    pub fn compile(
        &mut self,
        manifest: &ScriptManifest,
        mode: ExecutionMode,
    ) -> Result<Vec<Diagnostic>> {
        extern "C" fn on_diag(raw: *const std::ffi::c_char, user_data: *mut std::ffi::c_void) {
            if raw.is_null() || user_data.is_null() {
                return;
            }
            let sink = unsafe { &mut *(user_data as *mut Vec<String>) };
            sink.push(
                unsafe { std::ffi::CStr::from_ptr(raw) }
                    .to_string_lossy()
                    .into_owned(),
            );
        }
        let mut raw_diags: Vec<String> = Vec::new();
        let limits = native::Limits {
            fuel: self.limits.fuel,
            max_time_ms: self.limits.max_time.as_millis() as u64,
            max_memory_bytes: self.limits.max_memory_bytes,
            max_call_depth: self.limits.max_call_depth,
        };
        let entry = std::ffi::CString::new(manifest.entry.as_str())
            .map_err(|_| Error::Manifest("entry path contains NUL".into()))?;
        let mode_i = match mode {
            ExecutionMode::Interpreter => 0,
            ExecutionMode::Aot => 1,
            ExecutionMode::Jit => 2,
            ExecutionMode::Hybrid => 3,
        };
        let rc = unsafe {
            native::tork_daslang_compile(
                self.host,
                entry.as_ptr(),
                mode_i,
                &limits,
                Some(on_diag),
                &mut raw_diags as *mut Vec<String> as *mut std::ffi::c_void,
            )
        };
        let diags: Vec<Diagnostic> = raw_diags.iter().map(|l| map_raw(l)).collect();
        if rc != 0 {
            return Err(Error::Native(format!(
                "compile {} failed ({rc}): {}",
                manifest.entry,
                self.last_error()
            )));
        }
        Ok(diags)
    }

    pub fn call_int(&mut self, function_name: &str) -> Result<i64> {
        let name = std::ffi::CString::new(function_name)
            .map_err(|_| Error::UnknownFunction(function_name.into()))?;
        let started = std::time::Instant::now();
        let mut out: i64 = 0;
        let rc = unsafe {
            native::tork_daslang_call_int(self.host, name.as_ptr(), &mut out)
        };
        if started.elapsed() > self.limits.max_time {
            return Err(Error::Sandbox(format!(
                "call {function_name} exceeded {:?} wall budget",
                self.limits.max_time
            )));
        }
        if rc != 0 {
            return Err(Error::Native(format!(
                "call {function_name} failed ({rc}): {}",
                self.last_error()
            )));
        }
        Ok(out)
    }
}

#[cfg(feature = "daslang-ffi")]
impl Drop for NativeHost {
    fn drop(&mut self) {
        unsafe { native::tork_daslang_destroy(self.host) }
    }
}

/// Compile one module through the native SDK. The host is
/// created, the entry file compiled + simulated, then dropped;
/// use `NativeHost` directly to keep it and call functions.
pub fn compile_module(
    manifest: &ScriptManifest,
    mode: ExecutionMode,
    limits: SandboxLimits,
) -> Result<Vec<Diagnostic>> {
    #[cfg(not(feature = "daslang-ffi"))]
    {
        let _ = (manifest, mode, limits);
        Err(Error::FeatureDisabled)
    }
    #[cfg(feature = "daslang-ffi")]
    {
        let mut host = NativeHost::new(limits)?;
        host.compile(manifest, mode)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_typed_failure_never_silent() {
        let m = ScriptManifest::parse("name = m\nversion = 0.1.0\n").unwrap();
        let err = compile_module(&m, ExecutionMode::Interpreter, SandboxLimits::default())
            .unwrap_err();
        if ffi_feature_enabled() {
            // SDK linked: the default entry file does not exist,
            // so this is a real native compile failure.
            assert!(matches!(err, Error::Native(_)), "{err}");
        } else {
            assert_eq!(err, Error::FeatureDisabled);
        }
    }
}
