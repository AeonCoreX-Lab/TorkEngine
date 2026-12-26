//! Resolve an upstream source checkout for a pin, in order:
//!
//! 1. `$TORK_<ENGINE>_DIR` — user-supplied checkout (validated
//!    against the pin's marker file).
//! 2. `vendor/<engine>/` inside this crate — user-vendored
//!    checkout, kept under the upstream licence with its
//!    LICENSE file intact. TorkEngine does not vendor upstream
//!    code itself.
//! 3. A shallow clone of the pinned tag into `OUT_DIR`
//!    (skipped when `TORK_PHYSICS_OFFLINE=1`, which turns a
//!    missing checkout into a clear error instead of a network
//!    fetch during the build).

use crate::pins::Pin;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn manifest_dir() -> PathBuf {
    PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap())
}

pub fn out_dir() -> PathBuf {
    PathBuf::from(std::env::var("OUT_DIR").unwrap())
}

fn valid(pin: &Pin, dir: &Path) -> bool {
    dir.join(pin.marker).is_file()
}

pub fn resolve_source(pin: &Pin) -> PathBuf {
    println!("cargo:rerun-if-env-changed={}", pin.env_dir);
    println!("cargo:rerun-if-env-changed=TORK_PHYSICS_OFFLINE");

    if let Ok(dir) = std::env::var(pin.env_dir) {
        let dir = PathBuf::from(dir);
        assert!(
            valid(pin, &dir),
            "{}={} does not look like a {} checkout (missing {}); \
             expected the pinned tag {} from {}",
            pin.env_dir,
            dir.display(),
            pin.name,
            pin.marker,
            pin.tag,
            pin.repo
        );
        return dir;
    }

    let vendored = manifest_dir().join("vendor").join(pin.name);
    if valid(pin, &vendored) {
        return vendored;
    }

    let dest = out_dir().join("upstream-src").join(pin.name);
    if valid(pin, &dest) {
        return dest;
    }
    assert!(
        std::env::var_os("TORK_PHYSICS_OFFLINE").is_none(),
        "upstream {} source not found and TORK_PHYSICS_OFFLINE is set: \
         set {} to a checkout of tag {} from {}, or place one in \
         vendor/{}/",
        pin.name,
        pin.env_dir,
        pin.tag,
        pin.repo,
        pin.name
    );

    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).expect("create OUT_DIR/upstream-src");
    }
    // Clone into a temp sibling, then rename, so an interrupted
    // fetch never leaves a half-checkout that looks valid.
    let tmp = dest.with_extension("clone-tmp");
    let _ = std::fs::remove_dir_all(&tmp);
    let status = Command::new("git")
        .args([
            "clone",
            "--depth",
            "1",
            "--branch",
            pin.tag,
            pin.repo,
        ])
        .arg(&tmp)
        .status()
        .unwrap_or_else(|e| {
            panic!(
                "failed to run git to fetch {} {}: {e}; set {} instead",
                pin.name, pin.tag, pin.env_dir
            )
        });
    assert!(
        status.success() && valid(pin, &tmp),
        "fetching {} tag {} from {} failed; set {} to a local checkout",
        pin.name,
        pin.tag,
        pin.repo,
        pin.env_dir
    );
    let _ = std::fs::remove_dir_all(&dest);
    std::fs::rename(&tmp, &dest).expect("rename fetched checkout");
    dest
}
