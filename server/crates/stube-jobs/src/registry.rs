//! The job kinds of every compiled-in, enabled module, built once at startup so that the
//! server and `stube worker` agree on them (D3).

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use stube_sdk::contributions::AllContributions;
use stube_sdk::jobs::JobKind;

/// A registered job kind and the module that owns it.
#[derive(Debug, Clone)]
pub struct KindInfo {
    /// The owning module.
    pub module: &'static str,
    /// The contribution.
    pub kind: JobKind,
}

/// Every registered job kind, by kind name.
#[derive(Debug, Clone, Default)]
pub struct KindRegistry {
    kinds: BTreeMap<String, KindInfo>,
    default_off: BTreeSet<&'static str>,
}

impl KindRegistry {
    /// The `JobKind` contributions of every enabled module; `default_enabled` says
    /// whether a module is on for households that made no choice.
    #[must_use]
    pub fn from_contributions(
        all: &AllContributions,
        default_enabled: impl Fn(&str) -> bool,
    ) -> Self {
        let mut registry = Self::default();
        for module in all.modules() {
            if !default_enabled(module) {
                registry.default_off.insert(module);
            }
        }
        for (module, kind) in all.get::<JobKind>() {
            registry.register(module, kind.clone());
        }
        registry
    }

    /// Registers `kind` for `module`; startup validation has already refused
    /// duplicates.
    pub fn register(&mut self, module: &'static str, kind: JobKind) {
        self.kinds
            .insert(kind.kind.clone(), KindInfo { module, kind });
    }

    /// Marks `module` as off for households that made no choice.
    pub fn default_off(&mut self, module: &'static str) {
        self.default_off.insert(module);
    }

    /// The kind `name`, if registered.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&KindInfo> {
        self.kinds.get(name)
    }

    /// Whether `module` is on for a household that made no choice.
    #[must_use]
    pub fn default_enabled(&self, module: &str) -> bool {
        !self.default_off.contains(module)
    }

    /// The modules that are off for households that made no choice.
    pub fn default_off_modules(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.default_off.iter().copied()
    }

    /// Every queue a registered kind runs on, in name order.
    pub fn queues(&self) -> impl Iterator<Item = &str> {
        let queues: BTreeSet<&str> = self
            .kinds
            .values()
            .map(|info| info.kind.queue.as_str())
            .collect();
        queues.into_iter()
    }

    /// The kinds that run on `queue`, with their leases.
    #[must_use]
    pub fn kinds_on(&self, queue: &str) -> BTreeMap<String, Duration> {
        self.kinds
            .values()
            .filter(|info| info.kind.queue == queue)
            .map(|info| (info.kind.kind.clone(), info.kind.lease))
            .collect()
    }
}
