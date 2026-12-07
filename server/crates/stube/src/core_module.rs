//! The `core` pseudo-module: how the core crates contribute routes, types, jobs, events
//! and tools, through the same contributions and validators as any module (R26).

use std::fmt;

use stube_sdk::{Capability, Contributions, Manifest, Module, ModuleError};

/// One core crate's contributions.
pub type CorePart = Box<dyn Fn(&mut Contributions) -> Result<(), ModuleError> + Send + Sync>;

/// The built-in module with id `core`, assembled from the core crates' parts. It is
/// registered with `Registry::register_core`, starts first and passes the same
/// contribution validators as every module.
#[derive(Default)]
pub struct CoreModule {
    parts: Vec<(&'static str, CorePart)>,
}

impl CoreModule {
    /// A core module without parts.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds the contributions of core crate `name` (e.g. `identity`).
    #[must_use]
    pub fn with_part(
        mut self,
        name: &'static str,
        part: impl Fn(&mut Contributions) -> Result<(), ModuleError> + Send + Sync + 'static,
    ) -> Self {
        self.parts.push((name, Box::new(part)));
        self
    }
}

impl fmt::Debug for CoreModule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list()
            .entries(self.parts.iter().map(|(name, _)| name))
            .finish()
    }
}

impl Module for CoreModule {
    fn manifest(&self) -> Manifest {
        // Identity's household routes check `core/household` permissions in
        // household transactions; the job runtime publishes the core's events.
        Manifest::new("core", env!("CARGO_PKG_VERSION"))
            .contract("^1")
            .capabilities(&[Capability::Db, Capability::Authz, Capability::Events])
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        for (name, part) in &self.parts {
            part(contributions).map_err(|e| ModuleError(format!("core part `{name}`: {e}")))?;
        }
        Ok(())
    }
}
