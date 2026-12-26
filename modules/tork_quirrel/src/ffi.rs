//! Native VM boundary.
//!
//! The C ABI is declared in `native/tork_quirrel.h`. There is no
//! build-script stub and no silent fallback: without the
//! `quirrel-ffi` feature every entry point returns
//! `Error::FeatureDisabled`; with it, until the real Quirrel C++
//! VM build/link lands (queued), they return the typed
//! `Error::NotImplemented`.

use crate::diagnostic::Diagnostic;
use crate::error::{Error, Result};
use crate::manifest::ScriptManifest;
use crate::sandbox::SandboxLimits;

/// True only when the optional compile-time tier is enabled.
/// Note: enabled != linked; see `compile_module`.
pub fn ffi_feature_enabled() -> bool {
    cfg!(feature = "quirrel-ffi")
}

#[cfg(feature = "quirrel-ffi")]
mod native {
    // Declarations mirror native/tork_quirrel.h. They are not
    // called until the VM is actually built and linked; calling
    // them today would be a link error by design, not a runtime
    // surprise.
    #[allow(dead_code)]
    extern "C" {
        pub fn tork_quirrel_create(stack_slots: u32, gc_threshold: u64) -> *mut std::ffi::c_void;
        pub fn tork_quirrel_destroy(vm: *mut std::ffi::c_void);
        pub fn tork_quirrel_load_module(
            vm: *mut std::ffi::c_void,
            entry_path: *const std::ffi::c_char,
            limits: *const std::ffi::c_void,
            on_diagnostic: Option<extern "C" fn(*const std::ffi::c_char, *mut std::ffi::c_void)>,
            user_data: *mut std::ffi::c_void,
        ) -> i32;
        pub fn tork_quirrel_resume_generator(vm: *mut std::ffi::c_void, generator_id: u64) -> i32;
        pub fn tork_quirrel_collect_garbage(vm: *mut std::ffi::c_void) -> i64;
    }
}

/// Compile/load one module through the native VM.
pub fn compile_module(
    _manifest: &ScriptManifest,
    _limits: SandboxLimits,
) -> Result<Vec<Diagnostic>> {
    #[cfg(not(feature = "quirrel-ffi"))]
    {
        Err(Error::FeatureDisabled)
    }
    #[cfg(feature = "quirrel-ffi")]
    {
        Err(Error::NotImplemented(
            "Quirrel VM compile/load (native/tork_quirrel.h declared; VM build/link queued)",
        ))
    }
}

/// Resume a suspended script generator/coroutine in the native VM.
pub fn resume_generator(_generator_id: u64) -> Result<()> {
    #[cfg(not(feature = "quirrel-ffi"))]
    {
        Err(Error::FeatureDisabled)
    }
    #[cfg(feature = "quirrel-ffi")]
    {
        Err(Error::NotImplemented(
            "Quirrel generator resume (native/tork_quirrel.h declared; VM build/link queued)",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_typed_failure_never_silent() {
        let m = ScriptManifest::parse("name = m\nversion = 0.1.0\n").unwrap();
        let err = compile_module(&m, SandboxLimits::default()).unwrap_err();
        let err2 = resume_generator(1).unwrap_err();
        if ffi_feature_enabled() {
            assert!(matches!(err, Error::NotImplemented(_)), "{err}");
            assert!(matches!(err2, Error::NotImplemented(_)), "{err2}");
        } else {
            assert_eq!(err, Error::FeatureDisabled);
            assert_eq!(err2, Error::FeatureDisabled);
        }
    }
}
