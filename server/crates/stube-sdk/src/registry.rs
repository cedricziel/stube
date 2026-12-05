use std::fmt;

use crate::{Manifest, Module};

/// Why a module could not be registered.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RegistryError {
    /// Another module with the same manifest id is already registered.
    #[error("module `{0}` is already registered")]
    Duplicate(&'static str),
}

/// The modules enabled in this server.
#[derive(Default)]
pub struct Registry {
    modules: Vec<Box<dyn Module>>,
}

impl fmt::Debug for Registry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.manifests()).finish()
    }
}

impl Registry {
    /// Adds a module to the registry.
    ///
    /// # Errors
    ///
    /// Returns [`RegistryError::Duplicate`] if a module with the same id is registered.
    pub fn register(&mut self, module: Box<dyn Module>) -> Result<(), RegistryError> {
        let id = module.manifest().id;
        if self.modules.iter().any(|m| m.manifest().id == id) {
            return Err(RegistryError::Duplicate(id));
        }
        self.modules.push(module);
        Ok(())
    }

    /// Manifests of all registered modules, in registration order.
    #[must_use]
    pub fn manifests(&self) -> Vec<Manifest> {
        self.modules.iter().map(|m| m.manifest()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(&'static str);

    impl Module for Fake {
        fn manifest(&self) -> Manifest {
            Manifest {
                id: self.0,
                version: "0.0.0",
            }
        }
    }

    #[test]
    fn rejects_a_second_module_with_the_same_id() {
        let mut registry = Registry::default();
        registry.register(Box::new(Fake("files"))).unwrap();

        let result = registry.register(Box::new(Fake("files")));

        assert_eq!(result, Err(RegistryError::Duplicate("files")));
        assert_eq!(registry.manifests().len(), 1);
    }

    #[test]
    fn lists_manifests_in_registration_order() {
        let mut registry = Registry::default();
        registry.register(Box::new(Fake("files"))).unwrap();
        registry.register(Box::new(Fake("photos"))).unwrap();

        let ids: Vec<_> = registry.manifests().iter().map(|m| m.id).collect();

        assert_eq!(ids, ["files", "photos"]);
    }
}
