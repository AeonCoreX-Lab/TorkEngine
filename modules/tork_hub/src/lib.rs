//! tork_hub — the Tork Module Hub core.
//!
//! Capability without mandatory complexity: the engine base stays
//! light, and a project downloads only the modules it enables.
//! This crate is the machinery behind that promise:
//!
//! - [`manifest`] — the module manifest format (name, version,
//!   compatibility, platforms, dependencies, distribution,
//!   licence, checksum).
//! - [`resolver`] — dependency resolution over a module index,
//!   with engine/platform checks and the never-default guard for
//!   restricted backends (FleX/XeSS class; default physics stays
//!   Jolt, daslang is the default scripting language with GDScript
//!   alongside).
//! - [`lockfile`] — `tork.lock`, pinning exact versions and
//!   artifact checksums per project.
//! - [`cache`] — content-addressed offline cache; verified packs
//!   install later with no network.
//! - [`plan_install`] — turns a lockfile plus cache state into
//!   the concrete download list the editor panel executes.
//!
//! Integrity is SHA-256 checksum pinning (manifest + lockfile).
//! Publisher signatures are not implemented yet and are not
//! claimed; see `docs/module-hub.md` for the honest limits.

pub mod cache;
pub mod lockfile;
pub mod manifest;
pub mod resolver;
pub mod sha256;
pub mod version;

pub use cache::Cache;
pub use lockfile::{LockedModule, Lockfile};
pub use manifest::{Distribution, Manifest, Tier};
pub use resolver::{Index, Resolution, Resolver};
pub use version::{Version, VersionReq};

/// What the editor must do for one locked module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallAction {
    /// Already in the offline cache, checksum-verified.
    Cached { name: String, sha256: String },
    /// Must be downloaded (then verified against the pin).
    Download { name: String, artifact: Option<String>, sha256: String },
    /// Builtin or source module: nothing to download.
    NoDownload { name: String },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstallPlan {
    pub actions: Vec<InstallAction>,
}

impl InstallPlan {
    pub fn downloads(&self) -> usize {
        self.actions
            .iter()
            .filter(|a| matches!(a, InstallAction::Download { .. }))
            .count()
    }

    pub fn is_offline_ready(&self) -> bool {
        self.downloads() == 0
    }
}

/// Diff a project lockfile against the offline cache. This is the
/// download-on-demand list behind the editor module panel: tick a
/// module, resolve, and only the missing packs are fetched.
pub fn plan_install(lockfile: &Lockfile, cache: &Cache) -> InstallPlan {
    let mut actions = Vec::new();
    for module in &lockfile.modules {
        match (module.distribution, &module.sha256) {
            (Distribution::Prebuilt, Some(digest)) => {
                if cache.contains(digest) {
                    actions.push(InstallAction::Cached {
                        name: module.name.clone(),
                        sha256: digest.clone(),
                    });
                } else {
                    actions.push(InstallAction::Download {
                        name: module.name.clone(),
                        artifact: module.artifact.clone(),
                        sha256: digest.clone(),
                    });
                }
            }
            _ => actions.push(InstallAction::NoDownload { name: module.name.clone() }),
        }
    }
    InstallPlan { actions }
}
