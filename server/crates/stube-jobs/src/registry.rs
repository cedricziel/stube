//! The job kinds of every compiled-in, enabled module, built once at startup so that the
//! server and `stube worker` agree on them (D3).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use stube_sdk::contributions::AllContributions;
use stube_sdk::jobs::JobKind;

use crate::dispatch::ActionHost;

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
    /// Runs the approved actions of household jobs; without one they are denied.
    action_host: Option<Arc<dyn ActionHost>>,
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

    /// Lets household jobs of these kinds ask `host` for the action they were approved for.
    pub fn run_actions(&mut self, host: Arc<dyn ActionHost>) {
        self.action_host = Some(host);
    }

    pub(crate) fn action_host(&self) -> Option<Arc<dyn ActionHost>> {
        self.action_host.clone()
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

    /// The kinds whose jobs those who manage the household see, in name order.
    pub fn household_visible(&self) -> impl Iterator<Item = &str> {
        self.kinds
            .values()
            .filter(|info| info.kind.household_visible)
            .map(|info| info.kind.kind.as_str())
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

    /// The kinds that run on `queue`, in name order.
    pub(crate) fn on_queue(&self, queue: &str) -> impl Iterator<Item = &KindInfo> {
        self.kinds
            .values()
            .filter(move |info| info.kind.queue == queue)
    }

    /// The kinds that run on `queue`, with their leases.
    #[must_use]
    pub fn kinds_on(&self, queue: &str) -> BTreeMap<String, Duration> {
        self.on_queue(queue)
            .map(|info| (info.kind.kind.clone(), info.kind.lease))
            .collect()
    }

    /// The modules that own kinds on any selected queue.
    #[must_use]
    pub fn modules_on_queues<'a>(
        &self,
        queues: impl IntoIterator<Item = &'a str>,
    ) -> BTreeSet<&'static str> {
        let queues: BTreeSet<&str> = queues.into_iter().collect();
        self.kinds
            .values()
            .filter(|info| queues.contains(info.kind.queue.as_str()))
            .map(|info| info.module)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use stube_sdk::BoxFuture;
    use stube_sdk::jobs::{JobCtx, JobHandler, JobKind, JobOutcome};

    use super::*;

    struct Handler;

    impl JobHandler for Handler {
        fn run(&self, _: JobCtx, _: String) -> BoxFuture<'static, JobOutcome> {
            Box::pin(async { JobOutcome::Done })
        }
    }

    #[test]
    fn selected_queues_return_only_their_module_owners() {
        let mut registry = KindRegistry::default();
        registry.register(
            "files",
            JobKind::new("files.copy-tree", Arc::new(Handler)).queue("files"),
        );
        registry.register(
            "photos",
            JobKind::new("photos.index", Arc::new(Handler)).queue("photos"),
        );
        assert_eq!(
            registry.modules_on_queues(["files"].into_iter()),
            ["files"].into()
        );
        assert_eq!(
            registry.modules_on_queues(["files", "photos"].into_iter()),
            ["files", "photos"].into()
        );
    }

    #[test]
    fn a_kind_is_shown_only_when_it_says_so() {
        let mut registry = KindRegistry::default();
        registry.register("files", JobKind::new("files.index", Arc::new(Handler)));
        registry.register(
            "music",
            JobKind::new("music.rescan", Arc::new(Handler)).household_visible(),
        );

        assert_eq!(
            registry.household_visible().collect::<Vec<_>>(),
            ["music.rescan"]
        );
    }
}
