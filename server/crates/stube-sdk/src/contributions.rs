//! Contributions: what modules (and the core pseudo-module) add to the core, as an open,
//! typed registry checked by one validator per kind before any listener binds (R25).

use std::any::{Any, TypeId};
use std::collections::{BTreeMap, HashMap};
use std::fmt;

use crate::actions::{ActionHandler, ActionHandlerValidator};
use crate::background_activity::{
    self, BackgroundActivityProvider, BackgroundActivityValidator, RefusedProvider,
};
use crate::content::{ContentSource, ContentSourceValidator};
use crate::dates::{DateSource, DateSourceValidator};
use crate::events::{EventSubscriber, EventSubscriberValidator, EventType, EventTypeValidator};
use crate::exports::{Exporter, ExporterValidator, Importer};
use crate::jobs::{JobKind, JobKindValidator, RecurringJob, RecurringJobValidator};
use crate::module::{Capability, Manifest};
use crate::notify::{NotificationKind, NotificationKindValidator};
use crate::objects::{ObjectResolver, ObjectResolverValidator};
use crate::purge::{PurgeHook, PurgeHookValidator};
use crate::registry::StartupOrder;
use crate::search::{SearchSource, SearchSourceValidator};
use crate::settings::{
    InstanceSettingsSchema, InstanceSettingsSchemaValidator, SettingsSchema,
    SettingsSchemaValidator,
};
use crate::snapshot::{BackfillDecl, BackfillValidator, SnapshotSource, SnapshotSourceValidator};
use crate::surface::{ClientSurface, ClientSurfaceValidator};
use crate::tag_subject::{TagSubject, TagSubjectValidator};
use crate::well_known::{WellKnownClaim, WellKnownClaimValidator};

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
    capabilities: &'static [Capability],
    slots: HashMap<TypeId, Slot>,
}

impl Contributions {
    pub(crate) fn new(module: &'static str) -> Self {
        Self {
            module,
            capabilities: &[],
            slots: HashMap::new(),
        }
    }

    pub(crate) const fn with_capabilities(mut self, capabilities: &'static [Capability]) -> Self {
        self.capabilities = capabilities;
        self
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

    /// Drops the contributions of kind `T` that `keep` refuses.
    pub(crate) fn retain<T: Contribution>(&mut self, mut keep: impl FnMut(&T) -> bool) {
        if let Some(slot) = self.slots.get_mut(&TypeId::of::<T>()) {
            slot.items
                .retain(|item| item.value.downcast_ref::<T>().is_some_and(&mut keep));
        }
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
            .field("capabilities", &self.capabilities)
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

    pub(crate) fn declares(&self, module: &'static str, capability: Capability) -> bool {
        self.modules.iter().any(|contributions| {
            contributions.module == module
                && contributions
                    .capabilities
                    .iter()
                    .any(|declared| declared.name() == capability.name())
        })
    }
}

/// Checks every contribution of one kind; registered by the crate that owns the kind
/// with [`Validators::register`].
pub trait ContributionValidator: Send + Sync {
    /// Checks all contributions of the kind across every enabled module.
    ///
    /// # Errors
    ///
    /// Every invalid item.
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>>;
}

/// `Ok` when no error was found.
pub(crate) fn into_result(errors: Vec<ContributionError>) -> Result<(), Vec<ContributionError>> {
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// The validators of every compiled-in kind, one per contribution type.
pub struct Validators {
    by_type: HashMap<TypeId, (&'static str, Box<dyn ContributionValidator>)>,
}

impl Validators {
    /// The validators for the kinds the SDK itself defines: [`WellKnownClaim`],
    /// [`ActionHandler`], snapshot sources, [`BackfillDecl`], [`ClientSurface`], [`JobKind`],
    /// [`RecurringJob`], [`EventType`], [`EventSubscriber`], content sources, date sources,
    /// object resolvers, [`PurgeHook`]s, [`SearchSource`], [`SettingsSchema`],
    /// [`InstanceSettingsSchema`] and [`BackgroundActivityProvider`].
    #[must_use]
    pub fn new() -> Self {
        let mut validators = Self {
            by_type: HashMap::new(),
        };
        validators.insert::<WellKnownClaim>(Box::new(WellKnownClaimValidator));
        validators.insert::<Box<dyn ActionHandler>>(Box::new(ActionHandlerValidator));
        validators.insert::<Box<dyn SnapshotSource>>(Box::new(SnapshotSourceValidator));
        validators.insert::<BackfillDecl>(Box::new(BackfillValidator));
        validators.insert::<ClientSurface>(Box::new(ClientSurfaceValidator));
        validators.insert::<JobKind>(Box::new(JobKindValidator));
        validators.insert::<RecurringJob>(Box::new(RecurringJobValidator));
        validators.insert::<EventType>(Box::new(EventTypeValidator));
        validators.insert::<EventSubscriber>(Box::new(EventSubscriberValidator));
        validators.insert::<Box<dyn ContentSource>>(Box::new(ContentSourceValidator));
        validators.insert::<Box<dyn DateSource>>(Box::new(DateSourceValidator));
        validators.insert::<Box<dyn ObjectResolver>>(Box::new(ObjectResolverValidator));
        validators.insert::<Box<dyn TagSubject>>(Box::new(TagSubjectValidator));
        validators.insert::<Box<dyn Exporter>>(Box::new(ExporterValidator));
        validators.insert::<Box<dyn Importer>>(Box::new(ExporterValidator));
        validators.insert::<Box<dyn PurgeHook>>(Box::new(PurgeHookValidator));
        validators.insert::<SearchSource>(Box::new(SearchSourceValidator));
        validators.insert::<SettingsSchema>(Box::new(SettingsSchemaValidator));
        validators.insert::<InstanceSettingsSchema>(Box::new(InstanceSettingsSchemaValidator));
        validators.insert::<BackgroundActivityProvider>(Box::new(BackgroundActivityValidator));
        validators.insert::<NotificationKind>(Box::new(NotificationKindValidator));
        validators
    }

    /// Registers the validator for contribution type `T`.
    ///
    /// # Errors
    ///
    /// Refuses a second validator for `T`, or for another type with the same kind name,
    /// so no check is silently replaced.
    pub fn register<T: Contribution>(
        &mut self,
        validator: Box<dyn ContributionValidator>,
    ) -> Result<(), DuplicateValidator> {
        if self.by_type.values().any(|(kind, _)| *kind == T::KIND) {
            return Err(DuplicateValidator(T::KIND));
        }
        self.insert::<T>(validator);
        Ok(())
    }

    fn insert<T: Contribution>(&mut self, validator: Box<dyn ContributionValidator>) {
        self.by_type.insert(TypeId::of::<T>(), (T::KIND, validator));
    }
}

impl Default for Validators {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for Validators {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut kinds: Vec<_> = self.by_type.values().map(|(kind, _)| *kind).collect();
        kinds.sort_unstable();
        f.debug_list().entries(kinds).finish()
    }
}

/// A second validator for a contribution kind.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a validator for contribution kind `{0}` is already registered")]
pub struct DuplicateValidator(pub &'static str);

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
    let mut names: Vec<String> = modules.iter().map(|m| format!("`{m}`")).collect();
    names.dedup();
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
    /// Background activity providers left out as invalid or over budget; the host logs
    /// them as warnings.
    pub refused: Vec<RefusedProvider>,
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
        let mut contributions =
            Contributions::new(manifest.id).with_capabilities(manifest.capabilities);
        if let Err(error) = module.contribute(&mut contributions) {
            // A half-built set would only add misleading errors.
            errors.push(ContributionError {
                modules: vec![manifest.id],
                kind: "contribute",
                item: manifest.id.to_owned(),
                reason: error.to_string(),
            });
            continue;
        }
        // The core owns every capability; only modules declare them.
        if manifest.id != crate::CORE_ID {
            warnings.extend(undeclared_capabilities(manifest, &contributions));
        }
        #[cfg(feature = "core-mint")]
        if manifest
            .capabilities
            .iter()
            .any(|c| c.name() == Capability::Records.name())
        {
            contributions.add(crate::records::collection_type());
            contributions.add(crate::records::record_type(manifest.id));
        }
        modules.push(contributions);
    }
    let all = AllContributions { modules };

    // Every contributed type needs its own validator; keys are unique per type.
    let mut keys: HashMap<TypeId, BTreeMap<&str, &'static str>> = HashMap::new();
    for contributions in &all.modules {
        let mut slots: Vec<(&TypeId, &Slot)> = contributions.slots.iter().collect();
        slots.sort_unstable_by_key(|(_, slot)| slot.kind);
        for (type_id, slot) in slots {
            if !validators.by_type.contains_key(type_id) {
                errors.push(ContributionError {
                    modules: vec![contributions.module],
                    kind: slot.kind,
                    item: slot.kind.to_owned(),
                    reason: "no compiled-in component handles this kind".to_owned(),
                });
                continue;
            }
            let seen = keys.entry(*type_id).or_default();
            for key in slot.items.iter().filter_map(|item| item.key.as_deref()) {
                if let Some(first) = seen.insert(key, contributions.module) {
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
    let mut contributed: Vec<&(&'static str, Box<dyn ContributionValidator>)> = keys
        .keys()
        .filter_map(|type_id| validators.by_type.get(type_id))
        .collect();
    contributed.sort_unstable_by_key(|(kind, _)| *kind);
    for (_, validator) in contributed {
        if let Err(found) = validator.validate(&all) {
            errors.extend(found);
        }
    }

    into_result(errors)?;
    let mut all = all;
    let refused = background_activity::admit(&mut all.modules);
    Ok(Collected {
        contributions: all,
        warnings,
        refused,
    })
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
    use std::sync::Arc;

    use serde_json::json;

    use super::*;

    /// A resolver for one object type, for the duplicate-key test.
    struct Resolver(&'static str);

    impl ObjectResolver for Resolver {
        fn object_type(&self) -> &'static str {
            self.0
        }

        fn resolve<'a>(
            &'a self,
            _: &'a crate::ModuleCtx,
            _: &'a crate::TxScope,
            _: &'a [crate::GlobalId],
        ) -> crate::BoxFuture<'a, Result<Vec<crate::ObjectSummary>, crate::Problem>> {
            Box::pin(async { Ok(Vec::new()) })
        }
    }

    /// Accepts everything; the unique key is all `collect` checks for test kinds.
    struct KeyedOnly;

    impl ContributionValidator for KeyedOnly {
        fn validate(&self, _all: &AllContributions) -> Result<(), Vec<ContributionError>> {
            Ok(())
        }
    }
    use crate::notify::Channels;
    use crate::snapshot::SnapshotRecord;
    use crate::well_known::WellKnownClaim;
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

    fn validators() -> Validators {
        let mut validators = Validators::new();
        validators.register::<Thing>(Box::new(KeyedOnly)).unwrap();
        validators.register::<Indexed>(Box::new(KeyedOnly)).unwrap();
        validators
    }

    #[test]
    fn notification_kind_with_foreign_prefix_fails_startup() {
        let errors = collect_from(
            vec![("music", |c| {
                c.add(NotificationKind::new(
                    "files.scan-failed",
                    "storage",
                    "Storage",
                ));
            })],
            &Validators::new(),
        )
        .unwrap_err();

        assert_eq!(errors[0].item, "files.scan-failed");
        assert_eq!(errors[0].modules, vec!["music"]);
    }

    #[test]
    fn category_with_disagreeing_defaults_fails_startup() {
        let errors = collect_from(
            vec![
                ("files", |c| {
                    c.add(NotificationKind::new(
                        "files.folder-shared",
                        "sharing",
                        "Shared",
                    ));
                }),
                ("photos", |c| {
                    c.add(
                        NotificationKind::new("photos.shared", "sharing", "Shared")
                            .default_channels(Channels::none()),
                    );
                }),
            ],
            &Validators::new(),
        )
        .unwrap_err();

        assert!(errors[0].reason.contains("sharing"), "{}", errors[0].reason);
        assert!(errors[0].reason.contains("files.folder-shared"));
    }

    #[test]
    fn invalid_settings_default_fails_startup() {
        let errors = collect_from(
            vec![("calendar", |c| {
                c.add(SettingsSchema::new(
                    json!({"type": "object", "properties": {
                        "week_start": {
                            "type": "string",
                            "enum": ["monday", "sunday"],
                            "default": "Funday"
                        }
                    }}),
                    json!({"type": "object"}),
                ));
            })],
            &Validators::new(),
        )
        .unwrap_err();

        let message = errors[0].to_string();
        assert!(message.contains("calendar"), "{message}");
        assert!(message.contains("week_start"), "{message}");
    }

    #[test]
    fn duplicate_keyed_contribution_is_rejected() {
        let errors = collect_from(
            vec![("notes", |c| {
                c.add(Thing("note")).add(Thing("note")).add(Thing("folder"));
            })],
            &validators(),
        )
        .unwrap_err();

        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].modules, ["notes", "notes"]);
        assert_eq!(errors[0].kind, "thing");
        assert_eq!(errors[0].item, "note");
        let message = errors[0].to_string();
        assert!(message.starts_with("module `notes`: "), "{message}");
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
            &validators(),
        )
        .unwrap_err();
        assert_eq!(errors[0].modules, ["files", "notes"]);

        let collected = collect_from(
            vec![("notes", |c| {
                c.add(Thing("note")).add(Thing("folder"));
            })],
            &validators(),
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
    fn second_web_bundle_is_refused() {
        use crate::web::{Runtime, WebBundle, WebBundleMeta};

        fn bundle() -> WebBundle {
            WebBundle::new(
                "notes",
                WebBundleMeta::new("^1", Runtime::Bundled, "index.js"),
                &[],
            )
        }
        let mut validators = validators();
        validators
            .register::<WebBundle>(Box::new(KeyedOnly))
            .unwrap();

        let errors = collect_from(
            vec![("notes", |c| {
                c.add(bundle()).add(bundle());
            })],
            &validators,
        )
        .unwrap_err();

        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].kind, "web-bundle");
        assert_eq!(errors[0].item, "notes");
        assert_eq!(errors[0].reason, "contributed more than once");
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
            &validators(),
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

    #[test]
    fn core_contributions_need_no_capability() {
        let mut registry = Registry::default();
        registry
            .register_core(Box::new(Contributing("core", |c| {
                c.add(Indexed);
            })))
            .unwrap();
        let order = registry.resolve(&ModulesConfig::default()).unwrap();

        let collected = collect(&order, &validators()).unwrap();

        assert!(collected.warnings.is_empty(), "{:?}", collected.warnings);
    }

    /// Another type that reuses the `thing` kind name.
    struct Impostor;

    impl Contribution for Impostor {
        const KIND: &'static str = "thing";
    }

    #[test]
    fn type_reusing_a_validated_kind_name_is_refused() {
        // `Impostor` shares the name of a validated kind but has no validator itself,
        // so it cannot slip past `Thing`'s checks.
        let errors = collect_from(
            vec![("notes", |c| {
                c.add(Impostor);
            })],
            &validators(),
        )
        .unwrap_err();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].kind, "thing");
        assert!(errors[0].reason.contains("no compiled-in component"));

        let mut validators = validators();
        assert_eq!(
            validators.register::<Impostor>(Box::new(KeyedOnly)),
            Err(DuplicateValidator("thing"))
        );
        assert_eq!(
            validators.register::<Thing>(Box::new(KeyedOnly)),
            Err(DuplicateValidator("thing"))
        );
    }

    struct Failing;

    impl Module for Failing {
        fn manifest(&self) -> Manifest {
            Manifest::new("broken", "0.1.0").contract("^1")
        }

        fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
            c.add(Thing("x")).add(Thing("x"));
            Err(ModuleError("config missing".to_owned()))
        }
    }

    #[test]
    fn failed_contribute_reports_only_that_failure() {
        let mut registry = Registry::default();
        registry.register(Box::new(Failing)).unwrap();
        let order = registry.resolve(&ModulesConfig::default()).unwrap();

        let errors = collect(&order, &validators()).unwrap_err();

        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].modules, ["broken"]);
        assert!(errors[0].to_string().contains("config missing"));
    }

    fn claims(
        modules: Vec<(&'static str, Contribute)>,
    ) -> Result<Collected, Vec<ContributionError>> {
        collect_from(modules, &Validators::new())
    }

    #[test]
    fn valid_well_known_claim_is_registered() {
        let collected = claims(vec![("calendar", |c| {
            c.add(WellKnownClaim::new("caldav", "/dav/calendar/"));
        })])
        .unwrap();

        let claims: Vec<_> = collected.contributions.get::<WellKnownClaim>().collect();
        assert_eq!(claims.len(), 1);
        assert_eq!(claims[0].0, "calendar");
        assert_eq!(claims[0].1.name(), "caldav");
        assert_eq!(claims[0].1.target(), "/dav/calendar/");
    }

    #[test]
    fn duplicate_well_known_claim_names_both_modules() {
        let errors = claims(vec![
            ("calendar", |c| {
                c.add(WellKnownClaim::new("caldav", "/dav/calendar/"));
            }),
            ("tasks", |c| {
                c.add(WellKnownClaim::new("caldav", "/dav/tasks/"));
            }),
        ])
        .unwrap_err();

        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].kind, "well-known-claim");
        assert_eq!(errors[0].item, "caldav");
        assert_eq!(errors[0].modules, ["calendar", "tasks"]);
    }

    #[test]
    fn core_owned_well_known_name_is_refused() {
        for name in [
            "stube",
            "openid-configuration",
            "security.txt",
            "oauth-authorization-server",
            "oauth-protected-resource",
        ] {
            let validators = Validators::new();
            let mut registry = Registry::default();
            registry
                .register(Box::new(Claiming("calendar", name, "/dav/calendar/")))
                .unwrap();
            let order = registry.resolve(&ModulesConfig::default()).unwrap();

            let errors = collect(&order, &validators).unwrap_err();

            assert_eq!(errors.len(), 1, "{name}: {errors:?}");
            assert_eq!(errors[0].modules, ["calendar"]);
            assert_eq!(errors[0].item, name);
            assert!(errors[0].to_string().contains(name));
        }
    }

    #[test]
    fn claim_target_outside_dav_mount_is_refused() {
        for (name, target) in [
            ("caldav", "/dav/tasks/"),
            ("caldav", "/api/calendar/v1/"),
            ("caldav", "/dav/calendar"),
            ("caldav", "https://evil.example/dav/calendar/"),
            ("caldav", "/dav/calendar/../files/"),
            ("caldav", "/dav/calendar/%2e%2e/files/"),
            ("caldav", "/dav/calendar/..\\files/"),
            ("caldav", "/dav/calendar/?x=1"),
            ("caldav", "/dav/calendar/a b"),
            ("caldav", "/dav/calendar/\r\nSet-Cookie: x"),
            ("../caldav", "/dav/calendar/"),
            ("CalDAV", "/dav/calendar/"),
        ] {
            let mut registry = Registry::default();
            registry
                .register(Box::new(Claiming("calendar", name, target)))
                .unwrap();
            let order = registry.resolve(&ModulesConfig::default()).unwrap();

            let errors = collect(&order, &Validators::new()).unwrap_err();

            assert_eq!(errors.len(), 1, "{name} {target}: {errors:?}");
            assert_eq!(errors[0].modules, ["calendar"]);
        }
    }

    /// A module claiming one well-known name, with values known only at run time.
    struct Claiming(&'static str, &'static str, &'static str);

    impl Module for Claiming {
        fn manifest(&self) -> Manifest {
            Manifest::new(self.0, "0.1.0").contract("^1")
        }

        fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
            c.add(WellKnownClaim::new(self.1, self.2));
            Ok(())
        }
    }

    struct Source(&'static str);

    impl SnapshotSource for Source {
        fn event_type_prefix(&self) -> &'static str {
            self.0
        }

        fn page<'a>(
            &'a self,
            _ctx: &'a crate::ModuleCtx,
            _tx: &'a mut crate::HouseholdTx,
            _after: Option<&'a str>,
            _limit: u32,
        ) -> crate::BoxFuture<'a, Result<crate::snapshot::SnapshotPage, crate::Problem>> {
            Box::pin(async { Ok(crate::snapshot::SnapshotPage::new(Vec::new(), None)) })
        }
    }

    fn snapshots(
        modules: Vec<(&'static str, Contribute)>,
    ) -> Result<Collected, Vec<ContributionError>> {
        let mut registry = Registry::default();
        for (id, contribute) in modules {
            registry
                .register(Box::new(Contributing(id, contribute)))
                .unwrap();
        }
        let order = registry
            .resolve(&ModulesConfig::default().disable("contacts-off"))
            .unwrap();
        collect(&order, &Validators::new())
    }

    #[test]
    fn second_resolver_for_a_type_is_refused() {
        let errors = snapshots(vec![
            ("files", |c| {
                c.add::<Box<dyn ObjectResolver>>(Box::new(Resolver("files/file")));
            }),
            ("photos", |c| {
                c.add::<Box<dyn ObjectResolver>>(Box::new(Resolver("files/file")));
            }),
            ("contacts-off", |_| {}),
        ])
        .unwrap_err();

        let duplicate = errors
            .iter()
            .find(|error| error.reason == "contributed more than once")
            .expect("the duplicate key is reported");
        assert_eq!(duplicate.modules, ["files", "photos"]);
        assert_eq!(duplicate.item, "files/file");
    }

    #[test]
    fn backfill_with_a_source_is_accepted() {
        let collected = snapshots(vec![
            ("contacts", |c| {
                c.add::<Box<dyn SnapshotSource>>(Box::new(Source("dev.stube.contacts.contact")));
            }),
            ("calendar", |c| {
                c.add(BackfillDecl::new("birthdays", "dev.stube.contacts.contact"));
            }),
            ("contacts-off", |_| {}),
        ])
        .unwrap();

        assert_eq!(collected.contributions.get::<BackfillDecl>().count(), 1);
    }

    #[test]
    fn backfill_without_snapshot_source_fails() {
        let errors = snapshots(vec![
            ("contacts-off", |c| {
                c.add::<Box<dyn SnapshotSource>>(Box::new(Source("dev.stube.contacts.contact")));
            }),
            ("calendar", |c| {
                c.add(BackfillDecl::new("birthdays", "dev.stube.contacts.contact"));
            }),
        ])
        .unwrap_err();

        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].modules, ["calendar"]);
        assert_eq!(errors[0].kind, "backfill");
        assert_eq!(errors[0].item, "dev.stube.contacts.contact");
        let message = errors[0].to_string();
        assert!(message.contains("`calendar`") && message.contains("dev.stube.contacts.contact"));
    }

    /// Pages no documents.
    struct NoDocuments;

    impl crate::search::DocumentSource for NoDocuments {
        fn page<'a>(
            &'a self,
            _: &'a crate::TxScope,
            _: Option<String>,
        ) -> crate::BoxFuture<'a, Result<crate::DocumentPage, crate::Problem>> {
            Box::pin(async { Ok(crate::DocumentPage::new(Vec::new(), None)) })
        }
    }

    #[test]
    fn collects_search_sources() {
        let collected = collect_from(
            vec![("notes", |c| {
                c.add(SearchSource::new("notes/note", Arc::new(NoDocuments)));
            })],
            &validators(),
        )
        .unwrap();

        let sources: Vec<&str> = collected
            .contributions
            .get::<SearchSource>()
            .map(|(_, source)| source.type_name.as_str())
            .collect();
        assert_eq!(sources, ["notes/note"]);
    }

    #[test]
    fn search_source_must_be_its_own_type() {
        let errors = collect_from(
            vec![("photos", |c| {
                c.add(SearchSource::new("notes/note", Arc::new(NoDocuments)));
            })],
            &validators(),
        )
        .unwrap_err();

        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].modules, ["photos"]);
        assert_eq!(errors[0].kind, "search-source");
        assert!(errors[0].reason.contains("photos/"), "{errors:?}");
    }

    #[test]
    fn second_snapshot_source_for_prefix_fails() {
        let errors = snapshots(vec![
            ("contacts", |c| {
                c.add::<Box<dyn SnapshotSource>>(Box::new(Source("dev.stube.contacts.contact")));
            }),
            ("contacts-v2", |c| {
                c.add::<Box<dyn SnapshotSource>>(Box::new(Source("dev.stube.contacts.contact")));
            }),
            ("contacts-off", |_| {}),
        ])
        .unwrap_err();

        // The second module also serves a prefix it does not own; the duplicate is
        // still reported naming both modules and the prefix.
        let duplicate = errors
            .iter()
            .find(|e| e.reason.contains("more than once"))
            .unwrap();
        assert_eq!(duplicate.modules, ["contacts", "contacts-v2"]);
        assert_eq!(duplicate.kind, "snapshot-source");
        assert_eq!(duplicate.item, "dev.stube.contacts.contact");
    }

    #[test]
    fn snapshot_source_must_serve_its_own_events() {
        for prefix in [
            "dev.stube.contacts.contact",
            "dev.stube.people",
            "dev.stube.people.",
            "dev.stube.people.Person",
            "",
            "*",
        ] {
            let mut registry = Registry::default();
            registry
                .register(Box::new(Serving("people", prefix)))
                .unwrap();
            let order = registry.resolve(&ModulesConfig::default()).unwrap();

            let errors = collect(&order, &Validators::default()).unwrap_err();

            assert_eq!(errors.len(), 1, "{prefix}: {errors:?}");
            assert_eq!(errors[0].modules, ["people"]);
            assert_eq!(errors[0].kind, "snapshot-source");
        }
    }

    #[test]
    fn duplicate_backfill_declaration_is_refused() {
        let errors = snapshots(vec![
            ("contacts", |c| {
                c.add::<Box<dyn SnapshotSource>>(Box::new(Source("dev.stube.contacts.contact")));
            }),
            ("calendar", |c| {
                c.add(BackfillDecl::new("birthdays", "dev.stube.contacts.contact"))
                    .add(BackfillDecl::new("birthdays", "dev.stube.contacts.contact"));
            }),
            ("contacts-off", |_| {}),
        ])
        .unwrap_err();

        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].kind, "backfill");
    }

    /// A module serving one snapshot prefix known only at run time.
    struct Serving(&'static str, &'static str);

    impl Module for Serving {
        fn manifest(&self) -> Manifest {
            Manifest::new(self.0, "0.1.0").contract("^1")
        }

        fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
            c.add::<Box<dyn SnapshotSource>>(Box::new(Source(self.1)));
            Ok(())
        }
    }

    #[test]
    fn snapshot_record_type_has_snapshot_suffix() {
        let source = Source("dev.stube.contacts.contact");
        assert_eq!(source.event_type(), "dev.stube.contacts.contact.snapshot");

        let subject: crate::GlobalId =
            "stube:contacts:contact:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10"
                .parse()
                .unwrap();
        let record = SnapshotRecord::new(
            subject.clone(),
            serde_json::json!({"birthday": "1990-04-01"}),
            time::OffsetDateTime::UNIX_EPOCH,
        );
        assert_eq!(record.subject, subject);
        assert_eq!(record.data["birthday"], "1990-04-01");
    }

    #[test]
    fn invalid_route_pattern_or_mime_is_refused() {
        let valid = claims(vec![("music", |c| {
            c.add(
                ClientSurface::new()
                    .nav("Music", "music")
                    .route("/music/album/{id}")
                    .open_with("audio/flac", "/music/play/{id}")
                    .share_target("audio/*", "/music/import")
                    .open_with("*/*", "/music/open/{id}"),
            );
        })]);
        assert!(valid.is_ok(), "{valid:?}");

        let cases: [(&str, Contribute); 10] = [
            ("uppercase mime", |c| {
                c.add(ClientSurface::new().open_with("Audio/FLAC", "/music/play/{id}"));
            }),
            ("wildcard type only", |c| {
                c.add(ClientSurface::new().open_with("*/flac", "/music/play/{id}"));
            }),
            ("no slash", |c| {
                c.add(ClientSurface::new().route("music/{id}"));
            }),
            ("bad parameter", |c| {
                c.add(ClientSurface::new().route("/music/{Id}"));
            }),
            ("repeated parameter", |c| {
                c.add(ClientSurface::new().route("/music/{id}/{id}"));
            }),
            ("empty segment", |c| {
                c.add(ClientSurface::new().route("/music//x"));
            }),
            ("bad mime", |c| {
                c.add(ClientSurface::new().open_with("audio", "/music/play/{id}"));
            }),
            ("bad handler route", |c| {
                c.add(ClientSurface::new().share_target("audio/flac", "/music?x=1"));
            }),
            ("bad icon", |c| {
                c.add(ClientSurface::new().nav("Music", "Music Note"));
            }),
            ("two surfaces", |c| {
                c.add(ClientSurface::new());
                c.add(ClientSurface::new());
            }),
        ];
        for (name, contribute) in cases {
            let errors = claims(vec![("music", contribute)]).unwrap_err();
            assert!(
                errors
                    .iter()
                    .all(|e| e.kind == "client-surface" && e.modules == ["music"]),
                "{name}: {errors:?}"
            );
        }
    }

    #[test]
    fn unknown_nav_icon_is_refused() {
        let errors = claims(vec![("music", |c| {
            c.add(ClientSurface::new().nav("Music", "music-note"));
        })])
        .unwrap_err();

        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].kind, "client-surface");
        assert!(
            errors[0]
                .reason
                .contains("`music-note` is not in the shared icon set"),
            "{errors:?}"
        );
    }

    #[test]
    fn route_declared_by_two_modules_is_refused() {
        let errors = claims(vec![
            ("files", |c| {
                c.add(ClientSurface::new().route("/files/folder/{id}"));
            }),
            ("music", |c| {
                c.add(ClientSurface::new().route("/files/folder/{id}"));
            }),
        ])
        .unwrap_err();

        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].modules, ["files", "music"]);
    }

    fn handler() -> Arc<dyn crate::jobs::JobHandler> {
        crate::jobs::typed_handler(|_ctx, _p: serde_json::Value| async {
            crate::jobs::JobOutcome::Done
        })
    }

    impl crate::jobs::JobPayload for serde_json::Value {
        const KIND: &'static str = "test.any";
    }

    struct Ignore;

    impl crate::events::EventHandler for Ignore {
        fn handle<'a>(
            &'a self,
            _tx: &'a mut crate::events::DeliveryTx,
            _ev: &'a crate::events::EventEnvelope,
        ) -> crate::BoxFuture<'a, Result<(), crate::jobs::ErrorCode>> {
            Box::pin(async { Ok(()) })
        }
    }

    fn subscriber(name: &str, pattern: &str) -> EventSubscriber {
        EventSubscriber::new(name, [pattern], Arc::new(Ignore))
    }

    #[test]
    fn job_kind_outside_module_prefix_rejected() {
        for kind in [
            "photos.thumbnail",
            "files",
            "files.",
            "files.Thumb",
            "filesx.a",
        ] {
            let mut contributions = Contributions::new("files");
            contributions.add(JobKind::new(kind, handler()));
            let all = AllContributions {
                modules: vec![contributions],
            };
            let errors = JobKindValidator.validate(&all).unwrap_err();
            assert_eq!(errors.len(), 1, "{kind}: {errors:?}");
            assert!(errors[0].reason.contains("`files.<name>`"), "{errors:?}");
        }

        let collected = claims(vec![("files", |c| {
            c.add(JobKind::new("files.thumbnail", handler()).queue("media"))
                .add(
                    RecurringJob::new("files.nightly", "files.thumbnail", "0 3 * * *")
                        .per_household(),
                );
        })])
        .unwrap();
        assert_eq!(collected.contributions.get::<JobKind>().count(), 1);

        let errors = claims(vec![("files", |c| {
            c.add(JobKind::new("files.thumbnail", handler()))
                .add(RecurringJob::new("files.nightly", "photos.x", "0 3 * * *").payload("{"));
        })])
        .unwrap_err();
        // Foreign kind, bad payload, and an instance schedule from a module.
        assert_eq!(errors.len(), 3, "{errors:?}");
        assert!(errors.iter().all(|e| e.kind == "recurring-job"));
    }

    #[test]
    fn priority_outside_minus1_to_1_rejected() {
        for priority in [-1, 0, 1] {
            let mut contributions = Contributions::new("files");
            contributions.add(JobKind::new("files.thumbnail", handler()).priority(priority));
            let all = AllContributions {
                modules: vec![contributions],
            };
            assert!(JobKindValidator.validate(&all).is_ok(), "{priority}");
        }
        for priority in [-2, 2, i8::MAX] {
            let mut contributions = Contributions::new("files");
            contributions.add(JobKind::new("files.thumbnail", handler()).priority(priority));
            let all = AllContributions {
                modules: vec![contributions],
            };
            let errors = JobKindValidator.validate(&all).unwrap_err();
            assert_eq!(errors.len(), 1);
            assert!(errors[0].reason.contains("is not -1, 0 or 1"), "{errors:?}");
        }
    }

    struct CoreSubscribing;

    impl Module for CoreSubscribing {
        fn manifest(&self) -> Manifest {
            Manifest::new(crate::CORE_ID, "0.1.0").contract("^1")
        }

        fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
            c.add(
                subscriber(
                    "core.jobs-household-purge",
                    "dev.stube.core.household.deleted",
                )
                .scope(crate::events::SubscriberScope::Instance),
            );
            Ok(())
        }
    }

    #[test]
    fn instance_subscriber_only_for_core_module() {
        let mut registry = Registry::default();
        registry.register_core(Box::new(CoreSubscribing)).unwrap();
        registry
            .register(Box::new(Contributing("contacts", |c| {
                c.add(subscriber("contacts.index", "dev.stube.**"))
                    .add(EventType::new("dev.stube.contacts.index.rebuilt"))
                    .add(
                        EventType::new("dev.stube.contacts.contact.created").client_visible("view"),
                    );
            })))
            .unwrap();
        let order = registry.resolve(&ModulesConfig::default()).unwrap();
        assert!(collect(&order, &Validators::new()).is_ok());

        let errors = claims(vec![("contacts", |c| {
            c.add(
                subscriber("contacts.purge", "dev.stube.core.household.deleted")
                    .scope(crate::events::SubscriberScope::Instance),
            );
        })])
        .unwrap_err();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].kind, "event-subscriber");
        assert!(errors[0].reason.contains("only the core"), "{errors:?}");

        let errors = claims(vec![("contacts", |c| {
            c.add(subscriber("files.index", "dev.stube.Files.*"))
                .add(EventSubscriber::new(
                    "contacts.none",
                    Vec::<String>::new(),
                    Arc::new(Ignore),
                ))
                .add(EventType::new("dev.stube.files.file.created"))
                .add(EventType::new("dev.stube.contacts.index"))
                .add(EventType::new("dev.stube.contacts.contact.created").client_visible(""))
                .add({
                    let mut ty = EventType::new("dev.stube.contacts.contact.deleted");
                    ty.client_visible = true;
                    ty
                });
        })])
        .unwrap_err();
        let kinds: Vec<_> = errors.iter().map(|e| (e.kind, e.item.as_str())).collect();
        assert_eq!(
            kinds,
            [
                ("event-subscriber", "files.index"),
                ("event-subscriber", "files.index"),
                ("event-subscriber", "contacts.none"),
                ("event-type", "dev.stube.files.file.created"),
                ("event-type", "dev.stube.contacts.index"),
                ("event-type", "dev.stube.contacts.contact.created"),
                ("event-type", "dev.stube.contacts.contact.deleted"),
            ]
        );
    }
}
