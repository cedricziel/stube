use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use crate::contributions::{Contribution, Contributions};
use crate::module::{Capability, Hosts, MODULE_CONTRACT_VERSION};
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
    /// The module configuration names a module that is not compiled in, or tries to
    /// disable the core.
    #[error("the module configuration names `{0}`, which is not a module it can configure")]
    UnknownConfiguredModule(String),
    /// An enabled module requires a module that is not compiled in or is disabled.
    #[error(
        "module `{module}` requires module `{required}`, which is {}",
        if *disabled { "disabled" } else { "not compiled in" }
    )]
    MissingRequirement {
        /// The requiring module.
        module: &'static str,
        /// The missing module.
        required: &'static str,
        /// Whether the required module is compiled in but disabled.
        disabled: bool,
    },
    /// A module declares a capability name the core does not know.
    #[error("module `{module}` declares the unknown capability `{capability}`")]
    UnknownCapability {
        /// The module id.
        module: &'static str,
        /// The declared name.
        capability: &'static str,
    },
    /// A module declares a capability that no compiled-in component provides.
    #[error(
        "module `{module}` declares capability `{capability}`, which this server does not provide"
    )]
    CapabilityNotProvided {
        /// The module id.
        module: &'static str,
        /// The capability name.
        capability: &'static str,
    },
    /// A module declares an HTTP host list, which no provider enforces yet.
    #[error("module `{module}` declares an HTTP host list, which this server does not enforce yet")]
    HostListNotEnforced {
        /// The module id.
        module: &'static str,
    },
    /// Module requirements form a cycle; the path starts and ends with the same id.
    #[error("module requirements form a cycle: {}", .0.join(" -> "))]
    Cycle(Vec<&'static str>),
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

/// Which compiled-in modules the instance enables (`[modules.<id>] enabled`). Every
/// module is enabled unless disabled here; resolving refuses to disable the core or to
/// configure a module that is not compiled in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModulesConfig {
    /// Every module id the configuration names, with its `enabled` value.
    configured: BTreeMap<String, bool>,
}

impl ModulesConfig {
    /// Disables module `id` for the whole instance.
    #[must_use]
    pub fn disable(mut self, id: impl Into<String>) -> Self {
        self.set_enabled(id, false);
        self
    }

    /// Enables or disables module `id` for the whole instance.
    pub fn set_enabled(&mut self, id: impl Into<String>, enabled: bool) {
        self.configured.insert(id.into(), enabled);
    }

    /// Whether module `id` is enabled.
    #[must_use]
    pub fn is_enabled(&self, id: &str) -> bool {
        self.configured.get(id).copied().unwrap_or(true)
    }
}

/// The enabled modules in startup order: the core first, then every module after the
/// modules it requires, ties broken by id.
pub struct StartupOrder<'a> {
    modules: Vec<(&'a Manifest, Arc<dyn Module>)>,
}

impl<'a> StartupOrder<'a> {
    /// Module ids in startup order.
    pub fn ids(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.modules.iter().map(|(m, _)| m.id)
    }

    /// Manifests and modules in startup order.
    pub fn iter(&'a self) -> impl Iterator<Item = (&'a Manifest, &'a dyn Module)> + 'a {
        self.modules.iter().map(|(m, module)| (*m, &**module))
    }

    /// The modules in startup order, as handles a 'static service can hold.
    pub fn handles(&self) -> impl Iterator<Item = (&'static str, Arc<dyn Module>)> + '_ {
        self.modules
            .iter()
            .map(|(m, module)| (m.id, Arc::clone(module)))
    }
}

impl fmt::Debug for StartupOrder<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.ids()).finish()
    }
}

/// The id of the core pseudo-module.
pub const CORE_ID: &str = "core";

/// Ids the core uses for itself and its crates (R26), plus `web` (the web shell's problem
/// namespace) and `system` (the shell's system apps under `/app/system/`).
pub const RESERVED_IDS: [&str; 14] = [
    CORE_ID,
    "identity",
    "authz",
    "jobs",
    "events",
    "blobs",
    "search",
    "mcp",
    "admin",
    "api",
    "web",
    "system",
    "ml-worker",
    "notify",
];

pub(crate) fn check_id(id: &'static str) -> Result<(), RegistryError> {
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
    modules: Vec<(Manifest, Arc<dyn Module>)>,
    /// Names of the capabilities some compiled-in component provides.
    provided: BTreeSet<&'static str>,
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
        self.insert(manifest, Arc::from(module))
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
        if manifest.id != CORE_ID {
            return Err(RegistryError::InvalidId {
                id: manifest.id,
                reason: "only the core pseudo-module registers through `register_core`",
            });
        }
        if !manifest.requires.is_empty() {
            return Err(RegistryError::InvalidId {
                id: manifest.id,
                reason: "the core pseudo-module starts first and cannot require modules",
            });
        }
        self.insert(manifest, Arc::from(module))
    }

    fn insert(&mut self, manifest: Manifest, module: Arc<dyn Module>) -> Result<(), RegistryError> {
        check_contract(&manifest, &MODULE_CONTRACT_VERSION)?;
        if self.modules.iter().any(|(m, _)| m.id == manifest.id) {
            return Err(RegistryError::Duplicate(manifest.id));
        }
        self.modules.push((manifest, module));
        Ok(())
    }

    /// Records that a compiled-in component provides `capability` (compared by name).
    pub fn provide(&mut self, capability: Capability) {
        self.provided.insert(capability.name());
    }

    /// The enabled modules in startup order.
    ///
    /// # Errors
    ///
    /// Returns [`RegistryError::UnknownConfiguredModule`] when `config` disables the core
    /// or names a module that is not registered,
    /// [`RegistryError::MissingRequirement`] when an enabled module requires a
    /// module that is not compiled in or is disabled, and [`RegistryError::Cycle`] when
    /// requirements form a cycle, [`RegistryError::UnknownCapability`],
    /// [`RegistryError::HostListNotEnforced`] and
    /// [`RegistryError::CapabilityNotProvided`] when an enabled module declares a
    /// capability the server does not know, does not enforce or provide.
    pub fn resolve(&self, config: &ModulesConfig) -> Result<StartupOrder<'_>, RegistryError> {
        if let Some((unknown, _)) = config.configured.iter().find(|(id, enabled)| {
            (id.as_str() == CORE_ID && !**enabled)
                || !self.modules.iter().any(|(m, _)| m.id == id.as_str())
        }) {
            return Err(RegistryError::UnknownConfiguredModule(unknown.clone()));
        }
        let enabled: BTreeMap<&'static str, (&Manifest, Arc<dyn Module>)> = self
            .modules
            .iter()
            .filter(|(m, _)| config.is_enabled(m.id))
            .map(|(m, module)| (m.id, (m, Arc::clone(module))))
            .collect();

        for (manifest, _) in enabled.values() {
            for &required in manifest.requires {
                if !enabled.contains_key(required) {
                    return Err(RegistryError::MissingRequirement {
                        module: manifest.id,
                        required,
                        disabled: self.modules.iter().any(|(m, _)| m.id == required),
                    });
                }
            }
        }

        for (manifest, _) in enabled.values() {
            for capability in manifest.capabilities {
                let name = capability.name();
                if !capability.is_known() {
                    return Err(RegistryError::UnknownCapability {
                        module: manifest.id,
                        capability: name,
                    });
                }
                if matches!(capability, Capability::HttpOutbound(Hosts::Allow(_))) {
                    return Err(RegistryError::HostListNotEnforced {
                        module: manifest.id,
                    });
                }
                if !self.provided.contains(name) {
                    return Err(RegistryError::CapabilityNotProvided {
                        module: manifest.id,
                        capability: name,
                    });
                }
            }
        }

        // Kahn's algorithm; the ready set orders the core first, then by id.
        let key = |id: &'static str| (id != CORE_ID, id);
        let mut waiting: BTreeMap<&'static str, usize> = enabled
            .iter()
            .map(|(id, (m, _))| (*id, m.requires.iter().collect::<BTreeSet<_>>().len()))
            .collect();
        let mut ready: BTreeSet<(bool, &'static str)> = waiting
            .iter()
            .filter(|(_, n)| **n == 0)
            .map(|(id, _)| key(id))
            .collect();
        let mut order = Vec::with_capacity(enabled.len());
        while let Some((_, id)) = ready.pop_first() {
            waiting.remove(id);
            order.push(enabled[id].clone());
            for (dependent, (m, _)) in &enabled {
                if m.requires.contains(&id)
                    && let Some(n) = waiting.get_mut(dependent)
                {
                    *n -= 1;
                    if *n == 0 {
                        ready.insert(key(dependent));
                    }
                }
            }
        }

        if waiting.is_empty() {
            Ok(StartupOrder { modules: order })
        } else {
            Err(RegistryError::Cycle(find_cycle(&enabled, &waiting)))
        }
    }

    /// Manifests of all registered modules, in registration order.
    #[must_use]
    pub fn manifests(&self) -> Vec<Manifest> {
        self.modules.iter().map(|(m, _)| m.clone()).collect()
    }

    /// Whether the compiled-in module `id` contributes a `T`, also when the instance
    /// disables it and [`contributions::collect`](crate::contributions::collect) leaves
    /// it out. A module whose `contribute` fails counts as contributing one.
    #[must_use]
    pub fn contributes<T: Contribution>(&self, id: &str) -> bool {
        self.modules
            .iter()
            .find(|(manifest, _)| manifest.id == id)
            .is_some_and(|(manifest, module)| {
                let mut contributions = Contributions::new(manifest.id);
                module.contribute(&mut contributions).is_err()
                    || contributions.get::<T>().next().is_some()
            })
    }
}

/// Walks requirements among the modules left after ordering, all of which wait on a
/// cycle, from the smallest id until an id repeats; returns that cycle.
fn find_cycle(
    enabled: &BTreeMap<&'static str, (&Manifest, Arc<dyn Module>)>,
    waiting: &BTreeMap<&'static str, usize>,
) -> Vec<&'static str> {
    let mut path: Vec<&'static str> = Vec::new();
    let mut current = waiting.keys().next().copied();
    while let Some(id) = current {
        if let Some(start) = path.iter().position(|p| *p == id) {
            let mut cycle = path.split_off(start);
            cycle.push(id);
            return cycle;
        }
        path.push(id);
        current = enabled[id]
            .0
            .requires
            .iter()
            .copied()
            .filter(|r| waiting.contains_key(r))
            .min();
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Capability;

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
    fn mandatory_tool_confirmation_is_additive_for_module_contracts() {
        assert_eq!(
            check_contract(&WithContract("^1").manifest(), &MODULE_CONTRACT_VERSION),
            Ok(())
        );
        assert_eq!(
            check_contract(&WithContract("^1.5").manifest(), &MODULE_CONTRACT_VERSION),
            Ok(())
        );
        assert!(check_contract(&WithContract("^1.6").manifest(), &MODULE_CONTRACT_VERSION).is_ok());
        assert!(check_contract(&WithContract("^1.7").manifest(), &MODULE_CONTRACT_VERSION).is_ok());
        assert!(check_contract(&WithContract("^1.8").manifest(), &MODULE_CONTRACT_VERSION).is_ok());
        assert!(check_contract(&WithContract("^1.9").manifest(), &MODULE_CONTRACT_VERSION).is_ok());
        assert!(
            check_contract(&WithContract("^1.10").manifest(), &MODULE_CONTRACT_VERSION).is_ok()
        );
        assert!(
            check_contract(&WithContract("^1.11").manifest(), &MODULE_CONTRACT_VERSION).is_ok()
        );
        assert!(
            check_contract(&WithContract("^1.12").manifest(), &MODULE_CONTRACT_VERSION).is_ok()
        );
        assert!(
            check_contract(&WithContract("^1.13").manifest(), &MODULE_CONTRACT_VERSION).is_ok()
        );
        for requirement in [
            "^1.14", "^1.15", "^1.16", "^1.17", "^1.18", "^1.19", "^1.20", "^1.21", "^1.22",
            "^1.23", "^1.24", "^1.25", "^1.26", "^1.27", "^1.28", "^1.29", "^1.30", "^1.31",
            "^1.32", "^1.33", "^1.34", "^1.35", "^1.36", "^1.37", "^1.38", "^1.39", "^1.40",
            "^1.41", "^1.42", "^1.43", "^1.44", "^1.45", "^1.46", "^1.47", "^1.48", "^1.49",
            "^1.50", "^1.51", "^1.52", "^1.53", "^1.54", "^1.55", "^1.56", "^1.57", "^1.58",
            "^1.59", "^1.60", "^1.61", "^1.62", "^1.63", "^1.64", "^1.65", "^1.66", "^1.67",
            "^1.68", "^1.69",
        ] {
            assert!(
                check_contract(
                    &WithContract(requirement).manifest(),
                    &MODULE_CONTRACT_VERSION
                )
                .is_ok()
            );
        }
        assert!(
            check_contract(&WithContract("^1.70").manifest(), &MODULE_CONTRACT_VERSION).is_err()
        );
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
    fn web_and_system_ids_are_reserved() {
        // `urn:stube:problem:web:…` and `/app/system/…` belong to the web shell (amendment C1).
        for id in ["web", "system"] {
            let mut registry = Registry::default();
            let error = registry.register(Box::new(Fake(id))).unwrap_err();
            assert!(
                matches!(error, RegistryError::InvalidId { id: rejected, reason } if rejected == id && reason.contains("reserved")),
                "{id}: {error:?}"
            );
        }
    }

    #[test]
    fn reserved_notify_namespace_is_rejected_as_module_id() {
        let error = Registry::default()
            .register(Box::new(Using("notify", &[])))
            .unwrap_err();

        assert!(
            matches!(error, RegistryError::InvalidId { id: "notify", reason } if reason.contains("reserved")),
            "{error}"
        );
    }

    #[test]
    fn contract_one_zero_module_still_resolves() {
        assert!(check_contract(&WithContract("^1").manifest(), &MODULE_CONTRACT_VERSION).is_ok());
    }

    #[test]
    fn ml_worker_id_is_reserved() {
        // `urn:stube:problem:ml-worker:…` belongs to the worker (photo-intelligence F26).
        let mut registry = Registry::default();
        let error = registry.register(Box::new(Fake("ml-worker"))).unwrap_err();
        assert!(
            matches!(error, RegistryError::InvalidId { id: "ml-worker", reason } if reason.contains("reserved")),
            "{error:?}"
        );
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
        assert!(matches!(
            Registry::default().register_core(Box::new(Requiring("core", &["files"]))),
            Err(RegistryError::InvalidId { id: "core", .. })
        ));
    }

    struct Requiring(&'static str, &'static [&'static str]);

    impl Module for Requiring {
        fn manifest(&self) -> Manifest {
            Manifest::new(self.0, "0.1.0")
                .contract("^1")
                .requires(self.1)
        }
    }

    fn build(modules: &[(&'static str, &'static [&'static str])]) -> Registry {
        let mut registry = Registry::default();
        for (id, requires) in modules {
            if *id == "core" {
                registry
                    .register_core(Box::new(Requiring(id, requires)))
                    .unwrap();
            } else {
                registry
                    .register(Box::new(Requiring(id, requires)))
                    .unwrap();
            }
        }
        registry
    }

    fn order(registry: &Registry, config: &ModulesConfig) -> Vec<&'static str> {
        registry.resolve(config).unwrap().ids().collect()
    }

    #[test]
    fn required_module_starts_first() {
        let registry = build(&[("photos", &["files"]), ("files", &[]), ("core", &[])]);

        assert_eq!(
            order(&registry, &ModulesConfig::default()),
            ["core", "files", "photos"]
        );

        let registry = registry_chain();
        assert_eq!(
            order(&registry, &ModulesConfig::default()),
            ["core", "notes", "zfiles", "albums", "photos"]
        );
    }

    /// `photos` requires `albums` and `zfiles`; `albums` requires `zfiles`.
    fn registry_chain() -> Registry {
        build(&[
            ("photos", &["albums", "zfiles"]),
            ("albums", &["zfiles"]),
            ("zfiles", &[]),
            ("notes", &[]),
            ("core", &[]),
        ])
    }

    #[test]
    fn independent_modules_order_by_id() {
        let registry = build(&[
            ("photos", &[]),
            ("files", &[]),
            ("core", &[]),
            ("calendar", &[]),
        ]);

        assert_eq!(
            order(&registry, &ModulesConfig::default()),
            ["core", "calendar", "files", "photos"]
        );
        assert_eq!(
            order(&registry, &ModulesConfig::default().disable("files")),
            ["core", "calendar", "photos"]
        );
    }

    #[test]
    fn missing_or_disabled_requirement_is_an_error() {
        let registry = build(&[("photos", &["files"]), ("files", &[])]);
        let error = registry
            .resolve(&ModulesConfig::default().disable("files"))
            .unwrap_err();
        assert_eq!(
            error,
            RegistryError::MissingRequirement {
                module: "photos",
                required: "files",
                disabled: true,
            }
        );
        let message = error.to_string();
        assert!(
            message.contains("`photos`") && message.contains("`files`"),
            "{message}"
        );

        let registry = build(&[("photos", &["files"])]);
        let error = registry.resolve(&ModulesConfig::default()).unwrap_err();
        assert_eq!(
            error,
            RegistryError::MissingRequirement {
                module: "photos",
                required: "files",
                disabled: false,
            }
        );

        // Disabling an unknown module or the core is a configuration error.
        for id in ["fiels", "core"] {
            assert_eq!(
                build(&[("files", &[]), ("core", &[])])
                    .resolve(&ModulesConfig::default().disable(id))
                    .unwrap_err(),
                RegistryError::UnknownConfiguredModule(id.to_owned())
            );
        }
        let mut enabling_unknown = ModulesConfig::default();
        enabling_unknown.set_enabled("fiels", true);
        assert_eq!(
            build(&[("files", &[])])
                .resolve(&enabling_unknown)
                .unwrap_err(),
            RegistryError::UnknownConfiguredModule("fiels".to_owned())
        );
        let mut enabling_core = ModulesConfig::default();
        enabling_core.set_enabled("core", true);
        assert!(build(&[("core", &[])]).resolve(&enabling_core).is_ok());

        // A disabled module's own requirements do not matter.
        let registry = build(&[("photos", &["files"])]);
        assert_eq!(
            order(&registry, &ModulesConfig::default().disable("photos")),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn cycle_is_reported_with_path() {
        let registry = build(&[("a", &["b"]), ("b", &["a"]), ("c", &[])]);
        let error = registry.resolve(&ModulesConfig::default()).unwrap_err();
        assert_eq!(error, RegistryError::Cycle(vec!["a", "b", "a"]));
        assert!(error.to_string().contains("a -> b -> a"), "{error}");

        let registry = build(&[("a", &["a"])]);
        assert_eq!(
            registry.resolve(&ModulesConfig::default()).unwrap_err(),
            RegistryError::Cycle(vec!["a", "a"])
        );

        let registry = build(&[("photos", &["files", "files"]), ("files", &[])]);
        assert_eq!(
            order(&registry, &ModulesConfig::default()),
            ["files", "photos"]
        );

        let registry = build(&[("x", &["y"]), ("y", &["z"]), ("z", &["y"])]);
        assert_eq!(
            registry.resolve(&ModulesConfig::default()).unwrap_err(),
            RegistryError::Cycle(vec!["y", "z", "y"])
        );
    }

    struct Using(&'static str, &'static [Capability]);

    impl Module for Using {
        fn manifest(&self) -> Manifest {
            Manifest::new(self.0, "0.1.0")
                .contract("^1")
                .capabilities(self.1)
        }
    }

    #[test]
    fn declared_capability_without_provider_fails() {
        let mut registry = Registry::default();
        registry.provide(Capability::Db);
        registry
            .register(Box::new(Using(
                "calendar",
                &[Capability::Db, Capability::Notify],
            )))
            .unwrap();

        let error = registry.resolve(&ModulesConfig::default()).unwrap_err();

        assert_eq!(
            error,
            RegistryError::CapabilityNotProvided {
                module: "calendar",
                capability: "notify",
            }
        );
        assert!(error.to_string().contains("`calendar`") && error.to_string().contains("`notify`"));

        registry.provide(Capability::Notify);
        assert!(registry.resolve(&ModulesConfig::default()).is_ok());
        // Named spellings of known capabilities are the same capability.
        let mut registry = Registry::default();
        registry.provide(Capability::Blobs);
        registry
            .register(Box::new(Using("notes", &[Capability::Named("blobs")])))
            .unwrap();
        assert!(registry.resolve(&ModulesConfig::default()).is_ok());
        // A disabled module's capabilities are not checked.
        let mut registry = Registry::default();
        registry
            .register(Box::new(Using("calendar", &[Capability::Mail])))
            .unwrap();
        assert!(
            registry
                .resolve(&ModulesConfig::default().disable("calendar"))
                .is_ok()
        );
    }

    #[test]
    fn host_list_that_nobody_enforces_stops_the_start() {
        let mut registry = Registry::default();
        registry.provide(Capability::HttpOutbound(Hosts::Any));
        registry
            .register(Box::new(Using(
                "calendar",
                &[Capability::HttpOutbound(Hosts::Allow(&["school.example"]))],
            )))
            .unwrap();

        let error = registry.resolve(&ModulesConfig::default()).unwrap_err();

        assert_eq!(
            error,
            RegistryError::HostListNotEnforced { module: "calendar" }
        );
        assert!(
            error.to_string().contains("`calendar`")
                && error.to_string().contains("HTTP host list"),
            "{error}"
        );
    }

    #[test]
    fn unknown_capability_name_fails() {
        let mut registry = Registry::default();
        for capability in Capability::KNOWN {
            registry.provide(*capability);
        }
        registry
            .register(Box::new(Using("mind", &[Capability::Named("telepathy")])))
            .unwrap();

        let error = registry.resolve(&ModulesConfig::default()).unwrap_err();

        assert_eq!(
            error,
            RegistryError::UnknownCapability {
                module: "mind",
                capability: "telepathy",
            }
        );
        assert!(error.to_string().contains("`mind`") && error.to_string().contains("`telepathy`"));
    }
}
