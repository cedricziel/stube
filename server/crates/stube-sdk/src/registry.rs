use std::fmt;

use crate::module::MODULE_CONTRACT_VERSION;
use crate::{Manifest, Module};

/// Why a module could not be registered.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[non_exhaustive]
pub enum RegistryError {
    /// Another module with the same manifest id is already registered.
    #[error("module `{0}` is already registered")]
    Duplicate(&'static str),
    /// The module id is malformed or reserved for the core.
    #[error("module id `{id}` is not allowed: {reason}")]
    InvalidId {
        /// The rejected id.
        id: &'static str,
        /// Why it was rejected.
        reason: &'static str,
    },
    /// The module's contract range does not include the core's contract version.
    #[error(
        "module `{module}` was built for module contract `{range}`, \
         which does not include this server's contract version {core}"
    )]
    IncompatibleContract {
        /// The module id.
        module: &'static str,
        /// The declared contract range.
        range: &'static str,
        /// The core's contract version.
        core: semver::Version,
    },
}

/// Ids the core uses for itself and its crates (R26).
pub const RESERVED_IDS: [&str; 10] = [
    "core", "identity", "authz", "jobs", "events", "blobs", "search", "mcp", "admin", "api",
];

fn check_id(id: &'static str) -> Result<(), RegistryError> {
    let reason = if !crate::ids::is_valid_segment(id) {
        "it must match `[a-z][a-z0-9-]*` and be at most 32 characters"
    } else if id
        .strip_prefix('v')
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    {
        "ids of the form `v<number>` are reserved for API versions"
    } else if RESERVED_IDS.contains(&id) {
        "it is reserved for the core"
    } else {
        return Ok(());
    };
    Err(RegistryError::InvalidId { id, reason })
}

/// Refuses a module whose contract range does not include `core`, or that would also
/// accept the next major version (an open range such as `>=1` or `*`).
fn check_contract(manifest: &Manifest, core: &semver::Version) -> Result<(), RegistryError> {
    let next_major = semver::Version::new(core.major + 1, 0, 0);
    let compatible = semver::VersionReq::parse(manifest.contract)
        .is_ok_and(|r| r.matches(core) && !r.matches(&next_major));
    if compatible {
        Ok(())
    } else {
        Err(RegistryError::IncompatibleContract {
            module: manifest.id,
            range: manifest.contract,
            core: core.clone(),
        })
    }
}

/// The modules enabled in this server.
#[derive(Default)]
pub struct Registry {
    /// Each module with the manifest it returned at registration.
    modules: Vec<(Manifest, Box<dyn Module>)>,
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
    /// Returns [`RegistryError::InvalidId`] if the id is malformed, of the form
    /// `v<number>` or reserved for the core (`core` included),
    /// [`RegistryError::IncompatibleContract`] if the module's contract range
    /// does not include [`MODULE_CONTRACT_VERSION`], and [`RegistryError::Duplicate`] if a
    /// module with the same id is registered.
    pub fn register(&mut self, module: Box<dyn Module>) -> Result<(), RegistryError> {
        let manifest = module.manifest();
        check_id(manifest.id)?;
        self.insert(manifest, module)
    }

    /// Registers the core pseudo-module, the only holder of the id `core`.
    ///
    /// # Errors
    ///
    /// Returns [`RegistryError::InvalidId`] unless the module's id is `core`, and the
    /// errors of [`Registry::register`] otherwise.
    #[cfg(any(test, feature = "core-mint"))]
    pub fn register_core(&mut self, module: Box<dyn Module>) -> Result<(), RegistryError> {
        let manifest = module.manifest();
        if manifest.id != "core" {
            return Err(RegistryError::InvalidId {
                id: manifest.id,
                reason: "only the core pseudo-module registers through `register_core`",
            });
        }
        self.insert(manifest, module)
    }

    fn insert(&mut self, manifest: Manifest, module: Box<dyn Module>) -> Result<(), RegistryError> {
        check_contract(&manifest, &MODULE_CONTRACT_VERSION)?;
        if self.modules.iter().any(|(m, _)| m.id == manifest.id) {
            return Err(RegistryError::Duplicate(manifest.id));
        }
        self.modules.push((manifest, module));
        Ok(())
    }

    /// Manifests of all registered modules, in registration order.
    #[must_use]
    pub fn manifests(&self) -> Vec<Manifest> {
        self.modules.iter().map(|(m, _)| m.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(&'static str);

    impl Module for Fake {
        fn manifest(&self) -> Manifest {
            Manifest::new(self.0, "0.0.0").contract("^1")
        }
    }

    struct WithContract(&'static str);

    impl Module for WithContract {
        fn manifest(&self) -> Manifest {
            Manifest::new("notes", "0.1.0").contract(self.0)
        }
    }

    const CORE_1_3: semver::Version = semver::Version::new(1, 3, 0);

    #[test]
    fn incompatible_major_is_refused() {
        let error = check_contract(&WithContract("^2").manifest(), &CORE_1_3).unwrap_err();

        assert_eq!(
            error,
            RegistryError::IncompatibleContract {
                module: "notes",
                range: "^2",
                core: CORE_1_3,
            }
        );
        let message = error.to_string();
        for part in ["notes", "^2", "1.3.0"] {
            assert!(message.contains(part), "{message}");
        }
    }

    #[test]
    fn newer_minor_requirement_is_refused() {
        let error = check_contract(&WithContract("^1.4").manifest(), &CORE_1_3).unwrap_err();

        assert!(matches!(
            error,
            RegistryError::IncompatibleContract { range: "^1.4", .. }
        ));
        assert!(error.to_string().contains("^1.4"));
        assert!(check_contract(&WithContract("").manifest(), &CORE_1_3).is_err());
        assert!(check_contract(&WithContract("not a range").manifest(), &CORE_1_3).is_err());
        for open in ["*", ">=1", ">=1.0, <99"] {
            assert!(
                check_contract(&WithContract(open).manifest(), &CORE_1_3).is_err(),
                "{open}"
            );
        }

        let mut registry = Registry::default();
        assert!(matches!(
            registry.register(Box::new(WithContract("^2"))),
            Err(RegistryError::IncompatibleContract {
                module: "notes",
                ..
            })
        ));
        assert_eq!(registry.manifests().len(), 0);
    }

    #[test]
    fn compatible_range_is_accepted() {
        assert_eq!(
            check_contract(&WithContract("^1").manifest(), &CORE_1_3),
            Ok(())
        );
        assert_eq!(
            check_contract(&WithContract("^1.3").manifest(), &CORE_1_3),
            Ok(())
        );

        let mut registry = Registry::default();
        assert_eq!(registry.register(Box::new(WithContract("^1"))), Ok(()));
        assert!(registry.register(Box::new(Fake("photos"))).is_ok());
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

    #[test]
    fn rejects_reserved_and_malformed_ids() {
        let long = Box::leak("a".repeat(33).into_boxed_str());
        for id in [
            "core", "identity", "authz", "jobs", "events", "blobs", "search", "mcp", "admin",
            "api", "Files", "", "1files", "-files", "fi_les", "v1", "v42", long,
        ] {
            let mut registry = Registry::default();
            let error = registry.register(Box::new(Fake(id))).unwrap_err();
            assert!(
                matches!(error, RegistryError::InvalidId { id: rejected, .. } if rejected == id),
                "{id}: {error:?}"
            );
            assert!(error.to_string().contains(&format!("`{id}`")), "{error}");
            assert_eq!(registry.manifests().len(), 0);
        }

        let mut registry = Registry::default();
        for id in ["files", "v", "v1x", "photo-albums", &*"a".repeat(32).leak()] {
            assert_eq!(registry.register(Box::new(Fake(id))), Ok(()), "{id}");
        }
    }

    #[test]
    fn external_module_named_core_is_rejected() {
        let mut registry = Registry::default();
        assert!(matches!(
            registry.register(Box::new(Fake("core"))),
            Err(RegistryError::InvalidId { id: "core", .. })
        ));

        assert_eq!(registry.register_core(Box::new(Fake("core"))), Ok(()));
        assert_eq!(
            registry.register_core(Box::new(Fake("core"))),
            Err(RegistryError::Duplicate("core"))
        );
        assert!(matches!(
            Registry::default().register_core(Box::new(Fake("files"))),
            Err(RegistryError::InvalidId { id: "files", .. })
        ));
    }
}
