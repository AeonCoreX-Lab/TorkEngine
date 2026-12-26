//! Sandbox policy: what a script can and cannot see.
//!
//! The runtime loads only the safe standard libraries
//! (`table`, `string`, `math`, `utf8`, `coroutine`) — `os`, `io`,
//! `package` and `debug` are never loaded — and then removes the
//! dangerous base globals listed in [`REMOVED_GLOBALS`]. A script's
//! only reach into the host is the explicit host-function whitelist
//! (see `binding.rs`); there is no ambient filesystem, process,
//! environment, or module-loading access.

/// Standard-library globals that must never be present.
pub const DENIED_LIBRARIES: &[&str] = &["os", "io", "package", "debug"];

/// Base globals removed after VM creation: dynamic code loading and
/// anything that could reach outside the sandbox. `print` is also
/// removed — output is a host capability, so a game that wants script
/// logging registers its own whitelisted `log` function.
pub const REMOVED_GLOBALS: &[&str] = &[
    "os", "io", "package", "debug",
    "require", "load", "loadstring", "loadfile", "dofile",
    "collectgarbage", "print", "_G",
];

/// Names a host function may never take: denied/removed globals,
/// kept base functions a script relies on, and Lua keywords.
/// Registering one of these is a binding error, so a host function
/// can never shadow or resurrect a removed capability.
pub const RESERVED_NAMES: &[&str] = &[
    // denied / removed
    "os", "io", "package", "debug", "require", "load", "loadstring",
    "loadfile", "dofile", "collectgarbage", "print", "_G", "_VERSION",
    // kept base functions / loaded libraries
    "assert", "error", "ipairs", "pairs", "next", "pcall", "xpcall",
    "rawequal", "rawget", "rawlen", "rawset", "select", "setmetatable",
    "getmetatable", "tonumber", "tostring", "type", "warn",
    "coroutine", "math", "string", "table", "utf8",
    // Lua keywords
    "and", "break", "do", "else", "elseif", "end", "false", "for",
    "function", "goto", "if", "in", "local", "nil", "not", "or",
    "repeat", "return", "then", "true", "until", "while",
];

pub fn is_reserved(name: &str) -> bool {
    RESERVED_NAMES.contains(&name)
}

/// Lua identifier: `[A-Za-z_][A-Za-z0-9_]*`, max 64 bytes.
pub fn is_ident(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.bytes().next().is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserved_and_ident() {
        for n in DENIED_LIBRARIES {
            assert!(is_reserved(n), "{n} must be reserved");
        }
        assert!(is_ident("spawn_entity2"));
        assert!(!is_ident("2bad"));
        assert!(!is_ident("has-dash"));
        assert!(!is_ident(""));
    }
}
