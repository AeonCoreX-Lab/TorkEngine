//! Native SDK boundary.
//!
//! The C ABI is declared in `native/tork_daslang.h`. There is no
//! build-script stub and no silent fallback: without the
//! `daslang-ffi` feature every entry point returns
//! `Error::FeatureDisabled`; with it, until the real daslang C++
//! SDK build/link lands (queued), they return the typed
//! `Error::NotImplemented`.

use crate::diagnostic::Diagnostic;
use crate::error::{Error, Result};
use crate::manifest::ScriptManifest;
use crate::mode::ExecutionMode;
use crate::sandbox::SandboxLimits;

/// True only when the optional compile-time tier is enabled.
/// Note: enabled != linked; see `compile_module`.
pub fn ffi_feature_enabled() -> bool {
    cfg!(feature = "daslang-ffi")
}

#[cfg(feature = "daslang-ffi")]
mod native {
    // Declarations mirror native/tork_daslang.h. They are not called
    // until the SDK is actually built and linked; calling them today
    // would be a link error by design, not a runtime surprise.
    #[allow(dead_code)]
    extern "C" {
        pub fn tork_daslang_create() -> *mut std::ffi::c_void;
        pub fn tork_daslang_destroy(host: *mut std::ffi::c_void);
        pub fn tork_daslang_compile(
            host: *mut std::ffi::c_void,
            entry_path: *const std::ffi::c_char,
            mode: i32,
            limits: *const std::ffi::c_void,
            on_diagnostic: Option<extern "C" fn(*const std::ffi::c_char, *mut std::ffi::c_void)>,
            user_data: *mut std::ffi::c_void,
        ) -> i32;
    }
}

/// Compile one module through the native SDK.
pub fn compile_module(
    _manifest: &ScriptManifest,
    _mode: ExecutionMode,
    _limits: SandboxLimits,
) -> Result<Vec<Diagnostic>> {
    #[cfg(not(feature = "daslang-ffi"))]
    {
        Err(Error::FeatureDisabled)
    }
    #[cfg(feature = "daslang-ffi")]
    {
        Err(Error::NotImplemented(
            "daslang SDK compile (native/tork_daslang.h declared; SDK build/link queued)",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_typed_failure_never_silent() {
        let m = ScriptManifest::parse("name = m\nversion = 0.1.0\n").unwrap();
        let err = compile_module(&m, ExecutionMode::Interpreter, SandboxLimits::default()).unwrap_err();
        if ffi_feature_enabled() {
            assert!(matches!(err, Error::NotImplemented(_)), "{err}");
        } else {
            assert_eq!(err, Error::FeatureDisabled);
        }
    }
}
