//! Contributions: what modules (and the core pseudo-module) add to the core, as an open,
//! typed registry checked by one validator per kind before any listener binds (R25).

use std::any::{Any, TypeId};
use std::collections::{BTreeMap, HashMap};
use std::fmt;

use crate::module::{Capability, Manifest};
use crate::registry::StartupOrder;

/// Something a module adds to the core: a route, a tool, a well-known claim, …
///
/// Each type is one kind. The crate that owns a kind registers a
/// [`ContributionValidator`] for it; a kind nobody validates aborts startup.
pub trait Contribution: Any + Send + Sync {
    /// The kind name, e.g. `well-known-claim`.
    const KIND: &'static str;

    /// A key unique per kind across all modules, if the kind has one; duplicates are
    /// refused.
    fn key(&self) -> Option<String> {
        None
    }

    /// The capability a module needs to make this contribution; a module that has not
    /// declared it gets a startup warning.
    fn required_capability(&self) -> Option<Capability> {
        None
    }
}

struct Item {
    key: Option<String>,
    required: Option<Capability>,
    value: Box<dyn Any + Send + Sync>,
}

struct Slot {
    kind: &'static str,
    items: Vec<Item>,
}

/// One module's contributions, by kind.
pub struct Contributions {
    module: &'static str,
    slots: HashMap<TypeId, Slot>,
}

impl Contributions {
    pub(crate) fn new(module: &'static str) -> Self {
        Self {
            module,
            slots: HashMap::new(),
        }
    }

    /// The contributing module's id.
    #[must_use]
    pub const fn module(&self) -> &'static str {
        self.module
    }

    /// Adds a contribution.
    pub fn add<T: Contribution>(&mut self, item: T) -> &mut Self {
        let item = Item {
            key: item.key(),
            required: item.required_capability(),
            value: Box::new(item),
        };
        self.slots
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Slot {
                kind: T::KIND,
                items: Vec::new(),
            })
            .items
            .push(item);
        self
    }

    /// This module's contributions of kind `T`, in the order they were added.
    pub fn get<T: Contribution>(&self) -> impl Iterator<Item = &T> {
        self.slots
            .get(&TypeId::of::<T>())
            .into_iter()
            .flat_map(|slot| &slot.items)
            .filter_map(|item| item.value.downcast_ref::<T>())
    }
}

impl fmt::Debug for Contributions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut kinds: Vec<_> = self
            .slots
            .values()
            .map(|slot| (slot.kind, slot.items.len()))
            .collect();
        kinds.sort_unstable();
        f.debug_struct("Contributions")
            .field("module", &self.module)
            .field("kinds", &kinds)
            .finish()
    }
}

/// Every enabled module's contributions, in startup order.
#[derive(Debug)]
pub struct AllContributions {
    modules: Vec<Contributions>,
}

impl AllContributions {
    /// The ids of the enabled modules, in startup order.
    pub fn modules(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.modules.iter().map(Contributions::module)
    }

    /// Every contribution of kind `T` with its module, in startup order.
    pub fn get<T: Contribution>(&self) -> impl Iterator<Item = (&'static str, &T)> {
        self.modules
            .iter()
            .flat_map(|c| c.get::<T>().map(move |item| (c.module, item)))
    }
}

/// Checks every contribution of one kind; registered by the crate that owns the kind.
pub trait ContributionValidator: Send + Sync {
    /// The kind this validator checks ([`Contribution::KIND`]).
    fn kind(&self) -> &'static str;

    /// Checks all contributions of the kind across every enabled module.
    ///
    /// # Errors
    ///
    /// Every invalid item.
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>>;
}

/// The validators of every compiled-in kind.
#[derive(Default)]
pub struct Validators {
    by_kind: BTreeMap<&'static str, Box<dyn ContributionValidator>>,
}

impl Validators {
    /// The validators for the kinds the SDK itself defines.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers the validator for its kind, replacing any earlier one.
    pub fn register(&mut self, validator: Box<dyn ContributionValidator>) {
        self.by_kind.insert(validator.kind(), validator);
    }
}

impl fmt::Debug for Validators {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.by_kind.keys()).finish()
    }
}

/// A contribution that aborts startup.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{}: {kind} `{item}`: {reason}", list_modules(.modules))]
pub struct ContributionError {
    /// The modules involved (two for a duplicate).
    pub modules: Vec<&'static str>,
    /// The contribution kind.
    pub kind: &'static str,
    /// The offending item, usually its key.
    pub item: String,
    /// What is wrong.
    pub reason: String,
}

fn list_modules(modules: &[&'static str]) -> String {
    let names: Vec<String> = modules.iter().map(|m| format!("`{m}`")).collect();
    format!("module {}", names.join(" and "))
}

/// A module contributed a kind that needs a capability it did not declare.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("module `{module}` contributes {kind} but does not declare capability `{capability}`")]
pub struct UndeclaredCapability {
    /// The module id.
    pub module: &'static str,
    /// The contribution kind.
    pub kind: &'static str,
    /// The capability name.
    pub capability: &'static str,
}

/// The validated contributions of every enabled module.
#[derive(Debug)]
#[non_exhaustive]
pub struct Collected {
    /// The contributions.
    pub contributions: AllContributions,
    /// Contributions whose required capability the module did not declare; the host
    /// logs them as warnings.
    pub warnings: Vec<UndeclaredCapability>,
}

/// Collects the contributions of the modules in `order` and validates them: every kind
/// needs a validator, keys are unique per kind, and each kind's validator passes.
///
/// # Errors
///
/// Every failed `contribute`, unhandled kind, duplicate key and validator error.
pub fn collect(
    order: &StartupOrder<'_>,
    validators: &Validators,
) -> Result<Collected, Vec<ContributionError>> {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    let mut modules = Vec::new();
    for (manifest, module) in order.iter() {
        let mut contributions = Contributions::new(manifest.id);
        if let Err(error) = module.contribute(&mut contributions) {
            errors.push(ContributionError {
                modules: vec![manifest.id],
                kind: "contribute",
                item: manifest.id.to_owned(),
                reason: error.to_string(),
            });
        }
        warnings.extend(undeclared_capabilities(manifest, &contributions));
        modules.push(contributions);
    }
    let all = AllContributions { modules };

    // Two Rust types claiming one kind name would share keys and a validator.
    let mut kind_types: BTreeMap<&'static str, TypeId> = BTreeMap::new();
    for contributions in &all.modules {
        for (type_id, slot) in &contributions.slots {
            if kind_types
                .insert(slot.kind, *type_id)
                .is_some_and(|t| t != *type_id)
            {
                errors.push(ContributionError {
                    modules: vec![contributions.module],
                    kind: slot.kind,
                    item: slot.kind.to_owned(),
                    reason: "two contribution types use this kind name".to_owned(),
                });
            }
        }
    }

    // kind -> key -> first module; unhandled kinds once per module.
    let mut kinds: BTreeMap<&'static str, BTreeMap<&str, &'static str>> = BTreeMap::new();
    for contributions in &all.modules {
        let mut slots: Vec<&Slot> = contributions.slots.values().collect();
        slots.sort_unstable_by_key(|slot| slot.kind);
        for slot in slots {
            if !validators.by_kind.contains_key(slot.kind) {
                errors.push(ContributionError {
                    modules: vec![contributions.module],
                    kind: slot.kind,
                    item: slot.kind.to_owned(),
                    reason: "no compiled-in component handles this kind".to_owned(),
                });
            }
            let keys = kinds.entry(slot.kind).or_default();
            for key in slot.items.iter().filter_map(|item| item.key.as_deref()) {
                if let Some(first) = keys.insert(key, contributions.module) {
                    errors.push(ContributionError {
                        modules: vec![first, contributions.module],
                        kind: slot.kind,
                        item: key.to_owned(),
                        reason: "contributed more than once".to_owned(),
                    });
                }
            }
        }
    }
    for kind in kinds.keys() {
        if let Some(validator) = validators.by_kind.get(kind)
            && let Err(found) = validator.validate(&all)
        {
            errors.extend(found);
        }
    }

    if errors.is_empty() {
        Ok(Collected {
            contributions: all,
            warnings,
        })
    } else {
        Err(errors)
    }
}

fn undeclared_capabilities(
    manifest: &Manifest,
    contributions: &Contributions,
) -> Vec<UndeclaredCapability> {
    let mut found: Vec<UndeclaredCapability> = contributions
        .slots
        .values()
        .flat_map(|slot| {
            slot.items
                .iter()
                .map(move |item| (slot.kind, item.required))
        })
        .filter_map(|(kind, required)| {
            let capability = required?.name();
            let declared = manifest.capabilities.iter().any(|c| c.name() == capability);
            (!declared).then_some(UndeclaredCapability {
                module: manifest.id,
                kind,
                capability,
            })
        })
        .collect();
    found.sort_unstable_by_key(|w| (w.kind, w.capability));
    found.dedup();
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Capability, Manifest, Module, ModuleError, ModulesConfig, Registry};

    /// A keyed test contribution.
    struct Thing(&'static str);

    impl Contribution for Thing {
        const KIND: &'static str = "thing";

        fn key(&self) -> Option<String> {
            Some(self.0.to_owned())
        }
    }

    /// A contribution that needs the `search` capability.
    struct Indexed;

    impl Contribution for Indexed {
        const KIND: &'static str = "indexed";

        fn required_capability(&self) -> Option<Capability> {
            Some(Capability::Search)
        }
    }

    struct AcceptAll(&'static str);

    impl ContributionValidator for AcceptAll {
        fn kind(&self) -> &'static str {
            self.0
        }

        fn validate(&self, _all: &AllContributions) -> Result<(), Vec<ContributionError>> {
            Ok(())
        }
    }

    type Contribute = fn(&mut Contributions);

    struct Contributing(&'static str, Contribute);

    impl Module for Contributing {
        fn manifest(&self) -> Manifest {
            Manifest::new(self.0, "0.1.0").contract("^1")
        }

        fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
            (self.1)(c);
            Ok(())
        }
    }

    fn collect_from(
        modules: Vec<(&'static str, Contribute)>,
        validators: &Validators,
    ) -> Result<Collected, Vec<ContributionError>> {
        let mut registry = Registry::default();
        for (id, contribute) in modules {
            registry
                .register(Box::new(Contributing(id, contribute)))
                .unwrap();
        }
        let order = registry.resolve(&ModulesConfig::default()).unwrap();
        collect(&order, validators)
    }

    fn validators(kinds: &[&'static str]) -> Validators {
        let mut validators = Validators::new();
        for kind in kinds {
            validators.register(Box::new(AcceptAll(kind)));
        }
        validators
    }

    #[test]
    fn duplicate_keyed_contribution_is_rejected() {
        let errors = collect_from(
            vec![("notes", |c| {
                c.add(Thing("note")).add(Thing("note")).add(Thing("folder"));
            })],
            &validators(&["thing"]),
        )
        .unwrap_err();

        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].modules, ["notes", "notes"]);
        assert_eq!(errors[0].kind, "thing");
        assert_eq!(errors[0].item, "note");
        let message = errors[0].to_string();
        assert!(
            message.contains("`notes`") && message.contains("`note`"),
            "{message}"
        );

        let errors = collect_from(
            vec![
                ("files", |c| {
                    c.add(Thing("shared"));
                }),
                ("notes", |c| {
                    c.add(Thing("shared"));
                }),
            ],
            &validators(&["thing"]),
        )
        .unwrap_err();
        assert_eq!(errors[0].modules, ["files", "notes"]);

        let collected = collect_from(
            vec![("notes", |c| {
                c.add(Thing("note")).add(Thing("folder"));
            })],
            &validators(&["thing"]),
        )
        .unwrap();
        let things: Vec<_> = collected
            .contributions
            .get::<Thing>()
            .map(|(module, thing)| (module, thing.0))
            .collect();
        assert_eq!(things, [("notes", "note"), ("notes", "folder")]);
    }

    #[test]
    fn kind_without_validator_fails_startup() {
        let errors = collect_from(
            vec![("notes", |c| {
                c.add(Thing("note"));
            })],
            &Validators::new(),
        )
        .unwrap_err();

        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].modules, ["notes"]);
        assert_eq!(errors[0].kind, "thing");
        assert!(
            errors[0]
                .to_string()
                .contains("no compiled-in component handles"),
            "{}",
            errors[0]
        );
    }

    #[test]
    fn contribution_needing_undeclared_capability_warns() {
        let collected = collect_from(
            vec![("notes", |c| {
                c.add(Indexed);
            })],
            &validators(&["indexed"]),
        )
        .unwrap();

        assert_eq!(
            collected.warnings,
            [UndeclaredCapability {
                module: "notes",
                kind: "indexed",
                capability: "search",
            }]
        );
        let message = collected.warnings[0].to_string();
        assert!(
            message.contains("`notes`") && message.contains("`search`"),
            "{message}"
        );
    }

    /// Another type that reuses the `thing` kind name.
    struct Impostor;

    impl Contribution for Impostor {
        const KIND: &'static str = "thing";
    }

    #[test]
    fn two_types_with_one_kind_name_are_refused() {
        let errors = collect_from(
            vec![("notes", |c| {
                c.add(Thing("note")).add(Impostor);
            })],
            &validators(&["thing"]),
        )
        .unwrap_err();

        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].kind, "thing");
    }
}
