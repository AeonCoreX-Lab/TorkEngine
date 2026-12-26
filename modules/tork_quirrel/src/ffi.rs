//! Native VM boundary.
//!
//! The C ABI is declared in `native/tork_quirrel.h` and
//! implemented by `native/tork_quirrel_bridge.cpp` against the
//! real Quirrel VM (pinned commit in the crate README, MIT).
//! There is no silent fallback: without the `quirrel-ffi`
//! feature every entry point returns `Error::FeatureDisabled`;
//! with it, the VM is built from the pinned source and linked
//! (see `build.rs` and `.github/workflows/native-quirrel.yml`).

use crate::diagnostic::Diagnostic;
#[cfg(feature = "quirrel-ffi")]
use crate::diagnostic::map_raw;
use crate::error::{Error, Result};
use crate::manifest::ScriptManifest;
use crate::sandbox::SandboxLimits;

/// True only when the optional compile-time tier is enabled and
/// the native VM is linked.
pub fn ffi_feature_enabled() -> bool {
    cfg!(feature = "quirrel-ffi")
}

#[cfg(feature = "quirrel-ffi")]
mod native {
    use std::ffi::{c_char, c_void};

    #[repr(C)]
    pub struct Limits {
        pub fuel: u64,
        pub max_time_ms: u64,
        pub max_heap_bytes: u64,
        pub max_stack_slots: u32,
        pub max_call_depth: u32,
        pub max_live_generators: u32,
        pub max_collection_entries: u64,
    }

    pub type DiagnosticFn = Option<extern "C" fn(*const c_char, *mut c_void)>;

    extern "C" {
        pub fn tork_quirrel_create(stack_slots: u32, gc_threshold: u64) -> *mut c_void;
        pub fn tork_quirrel_destroy(vm: *mut c_void);
        pub fn tork_quirrel_load_module(
            vm: *mut c_void,
            entry_path: *const c_char,
            limits: *const Limits,
            on_diagnostic: DiagnosticFn,
            user_data: *mut c_void,
        ) -> i32;
        pub fn tork_quirrel_call_int(vm: *mut c_void, name: *const c_char, out: *mut i64) -> i32;
        pub fn tork_quirrel_start_generator(
            vm: *mut c_void,
            name: *const c_char,
            out_id: *mut u64,
        ) -> i32;
        pub fn tork_quirrel_resume_generator_int(
            vm: *mut c_void,
            generator_id: u64,
            out: *mut i64,
        ) -> i32;
        pub fn tork_quirrel_collect_garbage(vm: *mut c_void) -> i64;
        pub fn tork_quirrel_last_error(vm: *mut c_void) -> *const c_char;
    }
}

/// A live Quirrel VM. Only exists with the `quirrel-ffi`
/// feature; the sandbox surface is math + string libraries plus
/// whatever the host registers — no io/system ambient access.
#[cfg(feature = "quirrel-ffi")]
pub struct NativeVm {
    vm: *mut std::ffi::c_void,
    limits: SandboxLimits,
}

// The VM is single-threaded state owned by this handle; moving
// it between threads is fine, sharing it concurrently is not.
#[cfg(feature = "quirrel-ffi")]
unsafe impl Send for NativeVm {}

#[cfg(feature = "quirrel-ffi")]
impl NativeVm {
    pub fn new(manifest: &ScriptManifest, limits: SandboxLimits) -> Result<Self> {
        limits.check_manifest(manifest)?;
        let vm = unsafe {
            native::tork_quirrel_create(manifest.stack_slots, manifest.gc_threshold)
        };
        if vm.is_null() {
            return Err(Error::Native("tork_quirrel_create failed".into()));
        }
        Ok(NativeVm { vm, limits })
    }

    fn last_error(&self) -> String {
        unsafe {
            let p = native::tork_quirrel_last_error(self.vm);
            if p.is_null() {
                return "unknown native error".into();
            }
            std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned()
        }
    }

    /// Compile and load the manifest entry file. Diagnostics
    /// from the VM compiler are mapped to TorkEngine format.
    pub fn load_module(&mut self, manifest: &ScriptManifest) -> Result<Vec<Diagnostic>> {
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
            max_heap_bytes: self.limits.max_heap_bytes,
            max_stack_slots: self.limits.max_stack_slots,
            max_call_depth: self.limits.max_call_depth,
            max_live_generators: self.limits.max_live_generators,
            max_collection_entries: self.limits.max_collection_entries,
        };
        let entry = std::ffi::CString::new(manifest.entry.as_str())
            .map_err(|_| Error::Manifest("entry path contains NUL".into()))?;
        let rc = unsafe {
            native::tork_quirrel_load_module(
                self.vm,
                entry.as_ptr(),
                &limits,
                Some(on_diag),
                &mut raw_diags as *mut Vec<String> as *mut std::ffi::c_void,
            )
        };
        let diags: Vec<Diagnostic> = raw_diags.iter().map(|l| map_raw(l)).collect();
        if rc != 0 {
            return Err(Error::Native(format!(
                "load {} failed ({rc}): {}",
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
        let rc = unsafe { native::tork_quirrel_call_int(self.vm, name.as_ptr(), &mut out) };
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

    pub fn start_generator(&mut self, function_name: &str) -> Result<u64> {
        let name = std::ffi::CString::new(function_name)
            .map_err(|_| Error::UnknownFunction(function_name.into()))?;
        let mut id: u64 = 0;
        let rc = unsafe {
            native::tork_quirrel_start_generator(self.vm, name.as_ptr(), &mut id)
        };
        if rc != 0 {
            return Err(Error::Native(format!(
                "start generator {function_name} failed ({rc}): {}",
                self.last_error()
            )));
        }
        Ok(id)
    }

    /// Resume a generator; `Ok(Some(v))` yielded, `Ok(None)`
    /// finished.
    pub fn resume_generator(&mut self, generator_id: u64) -> Result<Option<i64>> {
        let mut out: i64 = 0;
        let rc = unsafe {
            native::tork_quirrel_resume_generator_int(self.vm, generator_id, &mut out)
        };
        match rc {
            0 => Ok(Some(out)),
            1 => Ok(None),
            _ => Err(Error::Native(format!(
                "resume generator {generator_id} failed ({rc}): {}",
                self.last_error()
            ))),
        }
    }

    pub fn collect_garbage(&mut self) -> i64 {
        unsafe { native::tork_quirrel_collect_garbage(self.vm) }
    }
}

#[cfg(feature = "quirrel-ffi")]
impl Drop for NativeVm {
    fn drop(&mut self) {
        unsafe { native::tork_quirrel_destroy(self.vm) }
    }
}

/// Compile/load one module through the native VM. The VM is
/// created, the entry file compiled and its top level run, then
/// the VM is dropped; use `NativeVm` directly to keep it and
/// call functions.
pub fn compile_module(
    manifest: &ScriptManifest,
    limits: SandboxLimits,
) -> Result<Vec<Diagnostic>> {
    #[cfg(not(feature = "quirrel-ffi"))]
    {
        let _ = (manifest, limits);
        Err(Error::FeatureDisabled)
    }
    #[cfg(feature = "quirrel-ffi")]
    {
        let mut vm = NativeVm::new(manifest, limits)?;
        vm.load_module(manifest)
    }
}

/// Resume a suspended script generator/coroutine. Generators
/// live inside a `NativeVm`; this free function exists only
/// for the feature-off typed error and always fails explicitly.
pub fn resume_generator(_generator_id: u64) -> Result<()> {
    Err(Error::FeatureDisabled)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_typed_failure_never_silent() {
        let m = ScriptManifest::parse("name = m\nversion = 0.1.0\n").unwrap();
        let err = compile_module(&m, SandboxLimits::default()).unwrap_err();
        if ffi_feature_enabled() {
            // VM linked: the default entry file does not exist,
            // so this is a real native load failure.
            assert!(matches!(err, Error::Native(_)), "{err}");
        } else {
            assert_eq!(err, Error::FeatureDisabled);
        }
        assert_eq!(resume_generator(1).unwrap_err(), Error::FeatureDisabled);
    }
}
