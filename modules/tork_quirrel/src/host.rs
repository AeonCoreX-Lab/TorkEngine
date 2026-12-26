//! Host facade tying the pieces together: manifest + bindings +
//! sandbox are validated before anything is queued; watcher
//! changes enqueue recompiles (coalesced); draining the queue
//! calls the native boundary, which today fails explicitly
//! (see `ffi`) — a module is never silently marked loaded.

use crate::binding::BindingRegistry;
use crate::budget::Budget;
use crate::diagnostic::Diagnostic;
use crate::error::Result;
use crate::ffi;
use crate::manifest::{Capability, ScriptManifest};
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

#[derive(Debug)]
pub struct ScriptHost {
    pub registry: BindingRegistry,
    pub limits: SandboxLimits,
    watcher: HotReloadWatcher,
    queue: CompileQueue,
    modules: Vec<(ScriptManifest, ModuleState)>,
}

impl ScriptHost {
    pub fn new(registry: BindingRegistry, limits: SandboxLimits) -> Result<Self> {
        limits.validate()?;
        Ok(Self {
            registry,
            limits,
            watcher: HotReloadWatcher::new(),
            queue: CompileQueue::new(64),
            modules: Vec::new(),
        })
    }

    /// A fresh GC/stack budget for one invocation of `module`,
    /// using the manifest's cycle-collector threshold.
    pub fn budget_for(&self, module: &str) -> Result<Option<Budget>> {
        match self.modules.iter().find(|(m, _)| m.name == module) {
            Some((manifest, _)) => Ok(Some(Budget::new(self.limits, manifest.gc_threshold)?)),
            None => Ok(None),
        }
    }

    /// Validate bindings + sandbox, then register and queue the
    /// first compile.
    pub fn add_module(&mut self, manifest: ScriptManifest) -> Result<()> {
        self.registry.check_manifest(&manifest)?;
        self.limits.check_manifest(&manifest)?;
        self.queue.enqueue(
            &manifest.name,
            Priority::Normal,
            0,
            manifest.has(Capability::BytecodeCache),
        )?;
        self.modules.push((manifest, ModuleState::Queued));
        Ok(())
    }

    pub fn state(&self, module: &str) -> Option<&ModuleState> {
        self.modules.iter().find(|(m, _)| m.name == module).map(|(_, s)| s)
    }
    pub fn queued(&self) -> usize {
        self.queue.len()
    }

    /// Feed watcher changes: any added/modified source of a
    /// hot-reload module re-queues it (coalesced by the queue);
    /// a removed entry file fails the module explicitly. Modules
    /// without the `hot_reload` capability are left untouched —
    /// their next compile is an explicit host decision.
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
                } else if change.kind != ChangeKind::Removed
                    && manifest.has(Capability::HotReload)
                {
                    if self.queue.enqueue(
                        &manifest.name,
                        Priority::Normal,
                        change.hash,
                        manifest.has(Capability::BytecodeCache),
                    )? {
                        queued += 1;
                    }
                    *state = ModuleState::Queued;
                }
            }
        }
        Ok(queued)
    }

    pub fn poll_and_requeue(&mut self, root: &Path) -> Result<Vec<FileChange>> {
        let sources: Vec<String> = self
            .modules
            .iter()
            .flat_map(|(m, _)| m.sources.clone())
            .collect();
        let changes = self.watcher.poll_fs(root, &sources)?;
        self.on_changes(&changes)?;
        Ok(changes)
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
            let result = ffi::compile_module(&manifest, self.limits);
            if let Some((_, state)) = self.modules.iter_mut().find(|(m, _)| m.name == request.module)
            {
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
    use crate::binding::HostClass;
    use crate::value::ValueType;

    fn host() -> ScriptHost {
        let mut registry = BindingRegistry::new();
        registry
            .register_class(HostClass {
                name: "Transform".into(),
                base: None,
                fields: vec![("position".into(), ValueType::Table)],
                methods: vec![],
                constructor: None,
            })
            .unwrap();
        registry.register_function("function log(string)".parse().unwrap()).unwrap();
        registry
            .register_generator("generator function patrol(Transform) -> table".parse().unwrap())
            .unwrap();
        ScriptHost::new(registry, SandboxLimits::default()).unwrap()
    }

    #[test]
    fn end_to_end_explicit_failure() {
        let mut h = host();
        let m = ScriptManifest::parse(
            "name = ai\nversion = 0.1.0\nclasses = Transform\n\
             imports = function log(string), generator function patrol(Transform) -> table\n",
        )
        .unwrap();
        h.add_module(m).unwrap();
        assert_eq!(h.queued(), 1);
        assert!(h.budget_for("ai").unwrap().is_some());
        // Hot-reload change coalesces with the pending first compile.
        let change = FileChange { path: "main.nut".into(), kind: ChangeKind::Modified, hash: 42 };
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
        let m = ScriptManifest::parse(
            "name = ai\nversion = 0.1.0\nimports = function exec(string)\n",
        )
        .unwrap();
        assert!(h.add_module(m).is_err());
        assert_eq!(h.queued(), 0);
    }

    #[test]
    fn no_hot_reload_capability_no_requeue() {
        let mut h = host();
        let m = ScriptManifest::parse(
            "name = ai\nversion = 0.1.0\ncapabilities = classes\nimports = function log(string)\n",
        )
        .unwrap();
        h.add_module(m).unwrap();
        h.process_queue();
        let change = FileChange { path: "main.nut".into(), kind: ChangeKind::Modified, hash: 7 };
        assert_eq!(h.on_changes(&[change]).unwrap(), 0);
        assert_eq!(h.queued(), 0);
    }
}
