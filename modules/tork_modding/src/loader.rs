use std::collections::BTreeSet;

use crate::assembler::assemble;
use crate::error::{Error, Result};
use crate::host::HostRegistry;
use crate::instruction::Program;
use crate::limits::Limits;
use crate::manifest::Manifest;
use crate::permission::Permission;
use crate::vm::{Outcome, Vm};

/// A mod that passed every load-time gate: manifest parsed, declared
/// permissions within host policy, bytecode assembled, entry label
/// present, and every host call whitelisted + permission-covered.
pub struct LoadedMod {
    pub manifest: Manifest,
    pub program: Program,
}

/// Load a mod from manifest text + bytecode source text.
///
/// `allowed` is host policy: the most any mod may be granted. The mod
/// is refused as a whole if it declares more than that, asks for a
/// forbidden capability (filesystem/network/...), uses a forbidden or
/// unknown instruction, or calls a host function that is not
/// whitelisted or needs an undeclared permission.
pub fn load_mod(
    manifest_text: &str,
    source: &str,
    host: &HostRegistry,
    allowed: &BTreeSet<Permission>,
    limits: Limits,
) -> Result<LoadedMod> {
    let manifest = Manifest::parse(manifest_text)?;
    manifest.check_allowed(allowed)?;
    let program = assemble(source)?;
    if program.label_pc(&manifest.entry).is_none() {
        return Err(Error::InvalidProgram(format!(
            "entry label '{}' not found in mod '{}'",
            manifest.entry, manifest.name
        )));
    }
    let vm = Vm::new(limits, manifest.permissions.clone())?;
    vm.validate(&program, host)?;
    Ok(LoadedMod { manifest, program })
}

impl LoadedMod {
    /// Run the mod's entry point under `limits`, with exactly the
    /// permissions its manifest declared (already checked against
    /// host policy at load time).
    pub fn run(&self, host: &HostRegistry, limits: Limits) -> Result<Outcome> {
        let vm = Vm::new(limits, self.manifest.permissions.clone())?;
        vm.run_entry(&self.program, host, &self.manifest.entry)
    }
}
