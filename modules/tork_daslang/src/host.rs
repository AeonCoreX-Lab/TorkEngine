use crate::binding::BindingRegistry;
use crate::diagnostic::Diagnostic;
use crate::error::Result;
use crate::ffi;
use crate::manifest::ScriptManifest;
use crate::mode::{select_mode, ExecutionMode, ModeConstraints};
use crate::queue::{CompileQueue, Priority};
use crate::sandbox::SandboxLimits;
use crate::watcher::{ChangeKind, FileChange, HotReloadWatcher};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModuleState {
    Registered,
    Queued,
    /// Compile was attempted and failed explicitly (typed error
    /// kept as text for the editor); never silently "loaded".
    Failed(String),
}

/// Host facade tying the pieces together: manifest + bindings are
/// validated before anything is queued; watcher changes enqueue
/// recompiles (coalesced); draining the queue calls the native
/// boundary, which today fails explicitly (see `ffi`).
#[derive(Debug)]
pub struct ScriptHost {
    pub registry: BindingRegistry,
    pub limits: SandboxLimits,
    pub constraints: ModeConstraints,
    watcher: HotReloadWatcher,
    queue: CompileQueue,
    modules: Vec<(ScriptManifest, ModuleState)>,
}

impl ScriptHost {
    pub fn new(registry: BindingRegistry, limits: SandboxLimits, constraints: ModeConstraints) -> Result<Self> {
        limits.validate()?;
        Ok(Self {
            registry,
            limits,
            constraints,
            watcher: HotReloadWatcher::new(),
            queue: CompileQueue::new(64),
            modules: Vec::new(),
        })
    }

    pub fn mode_for(&self, manifest: &ScriptManifest) -> Result<ExecutionMode> {
        select_mode(manifest.mode, self.constraints)
    }

    /// Validate bindings + mode, then register and queue first compile.
    pub fn add_module(&mut self, manifest: ScriptManifest) -> Result<ExecutionMode> {
        self.registry.check_manifest(&manifest)?;
        let mode = self.mode_for(&manifest)?;
        self.queue.enqueue(&manifest.name, mode, Priority::Normal, 0)?;
        self.modules.push((manifest, ModuleState::Queued));
        Ok(mode)
    }

    pub fn state(&self, module: &str) -> Option<&ModuleState> {
        self.modules.iter().find(|(m, _)| m.name == module).map(|(_, s)| s)
    }
    pub fn queued(&self) -> usize {
        self.queue.len()
    }

    /// Feed watcher changes: any added/modified source of a module
    /// re-queues it (coalesced by the queue); a removed entry file
    /// fails the module explicitly.
    pub fn on_changes(&mut self, changes: &[FileChange]) -> Result<usize> {
        let mut queued = 0;
        for change in changes {
            for (manifest, state) in &mut self.modules {
                if !manifest.sources.contains(&change.path) {
                    continue;
                }
                if change.kind == ChangeKind::Removed && change.path == manifest.entry {
                    *state = ModuleState::Failed(format!("entry source `{}` removed", change.path));
                    self.queue.cancel(&manifest.name);
                } else if change.kind != ChangeKind::Removed {
                    let mode = select_mode(manifest.mode, self.constraints)?;
                    if self.queue.enqueue(&manifest.name, mode, Priority::Normal, change.hash)? {
                        queued += 1;
                    }
                    *state = ModuleState::Queued;
                }
            }
        }
        Ok(queued)
    }

    pub fn poll_and_requeue(&mut self, root: &Path) -> Result<Vec<FileChange>> {
        let mut all = Vec::new();
        // Collect sources first to avoid borrowing modules + watcher.
        let sources: Vec<String> = self
            .modules
            .iter()
            .flat_map(|(m, _)| m.sources.clone())
            .collect();
        let changes = self.watcher.poll_fs(root, &sources)?;
        self.on_changes(&changes)?;
        all.extend(changes);
        Ok(all)
    }

    /// Drain the compile queue through the native boundary.
    /// Returns per-module results; failures are recorded in state.
    pub fn process_queue(&mut self) -> Vec<(String, Result<Vec<Diagnostic>>)> {
        let mut results = Vec::new();
        while let Some(request) = self.queue.pop() {
            let manifest = self
                .modules
                .iter()
                .find(|(m, _)| m.name == request.module)
                .map(|(m, _)| m.clone());
            let Some(manifest) = manifest else { continue };
            let result = ffi::compile_module(&manifest, request.mode, self.limits);
            if let Some((_, state)) = self.modules.iter_mut().find(|(m, _)| m.name == request.module) {
                *state = match &result {
                    Ok(_) => ModuleState::Registered,
                    Err(e) => ModuleState::Failed(e.to_string()),
                };
            }
            results.push((request.module, result));
        }
        results
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mode::ExecutionMode;

    fn host() -> ScriptHost {
        let mut registry = BindingRegistry::new();
        registry.register_function("fn log(string)".parse().unwrap()).unwrap();
        ScriptHost::new(
            registry,
            SandboxLimits::default(),
            ModeConstraints { hot_reload_wanted: true, ..Default::default() },
        )
        .unwrap()
    }

    #[test]
    fn end_to_end_explicit_failure() {
        let mut h = host();
        let m = ScriptManifest::parse("name = ai\nversion = 0.1.0\nimports = fn log(string)\n").unwrap();
        assert_eq!(h.add_module(m).unwrap(), ExecutionMode::Interpreter);
        assert_eq!(h.queued(), 1);
        // Hot-reload change coalesces with the pending first compile.
        let change = FileChange { path: "main.das".into(), kind: ChangeKind::Modified, hash: 42 };
        assert_eq!(h.on_changes(&[change]).unwrap(), 0);
        assert_eq!(h.queued(), 1);
        let results = h.process_queue();
        assert_eq!(results.len(), 1);
        assert!(results[0].1.is_err()); // FeatureDisabled or NotImplemented, never fake success
        assert!(matches!(h.state("ai"), Some(ModuleState::Failed(_))));
    }

    #[test]
    fn unregistered_import_refused_before_queue() {
        let mut h = host();
        let m = ScriptManifest::parse("name = ai\nversion = 0.1.0\nimports = fn exec(string)\n").unwrap();
        assert!(h.add_module(m).is_err());
        assert_eq!(h.queued(), 0);
    }
}
