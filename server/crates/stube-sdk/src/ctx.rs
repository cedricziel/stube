//! [`ModuleCtx`]: a module's only handle on the core. Every service accessor checks that
//! the module declared the capability (R50).

use std::any::Any;
use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use http::HeaderMap;
use prometheus_client::metrics::MetricType;
use prometheus_client::registry::{Metric, Registry};
use serde::de::DeserializeOwned;

use crate::BoxFuture;
use crate::activity::Activity;
#[cfg(any(test, feature = "core-mint"))]
use crate::activity::ModuleActivity;
use crate::authz::Authz;
use crate::blobs::Blobs;
use crate::changes::Changes;
use crate::content::Content;
use crate::dates::Dates;
use crate::events::Events;
use crate::household_modules::HouseholdModules;
use crate::http_outbound::HttpOutbound;
use crate::jobs::Jobs;
use crate::language::{self, Language, Languages};
use crate::module::Capability;
#[cfg(any(test, feature = "core-mint"))]
use crate::notify::ModuleNotify;
use crate::notify::Notify;
use crate::page::Cursors;
use crate::problem::{CoreProblem, Problem};
use crate::records::ComparisonApprovals;
use crate::scope::{HouseholdTx, TxScope, TxSource};
use crate::scratch::Scratch;
use crate::sealer::Sealer;
#[cfg(any(test, feature = "core-mint"))]
use crate::search::ModuleSearch;
use crate::search::Search;
use crate::server_folders::ServerFolders;
use crate::settings::{EffectiveSettings, InstanceSettings, Settings};
use crate::thumbnails::Thumbnails;

/// A service accessor was called for a capability the module cannot use.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum CapabilityError {
    /// The module's manifest does not declare the capability.
    #[error("module `{module}` uses capability `{capability}` without declaring it")]
    NotDeclared {
        /// The module id.
        module: &'static str,
        /// The capability name.
        capability: &'static str,
    },
    /// The service was registered as a different type than the one asked for.
    #[error("the `{capability}` service of module `{module}` is not of the requested type")]
    WrongType {
        /// The module id.
        module: &'static str,
        /// The capability name.
        capability: &'static str,
    },
}

/// The module's `[modules.<id>]` section did not deserialize.
#[derive(Debug, thiserror::Error)]
#[error("configuration section `modules.{module}`: {source}")]
pub struct ModuleConfigError {
    /// The module id.
    pub module: &'static str,
    /// What is wrong.
    #[source]
    pub source: serde_json::Error,
}

/// A host-built context is missing the service of a declared capability.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("module `{module}` declares capability `{capability}`, but no service for it was provided")]
pub struct MissingService {
    /// The module id.
    pub module: &'static str,
    /// The capability name.
    pub capability: &'static str,
}

/// The server's metrics registry. Every exposed name has one owner (`core` or a module
/// id); a second registration of a name is not registered but kept as a
/// [`MetricCollision`], which the server reports at startup.
#[derive(Default)]
pub struct SharedMetrics(Mutex<MetricsInner>);

#[derive(Default)]
struct MetricsInner {
    registry: Registry,
    owners: BTreeMap<String, String>,
    collisions: Vec<MetricCollision>,
}

/// Two registrations expose the same metric name.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("metric `{name}` is registered by both `{first}` and `{second}`")]
pub struct MetricCollision {
    /// The exposed name, e.g. `stube_a_b_x_total`.
    pub name: String,
    /// The owner that registered it first.
    pub first: String,
    /// The owner that registered it again.
    pub second: String,
}

impl SharedMetrics {
    /// Registers `metric` as `name` for `owner` (`core` or a module id), unless the
    /// exposed name is taken.
    pub fn register(&self, owner: &str, name: &str, help: &str, metric: impl Metric) {
        // Every name the exposition uses for this metric: the family name on `# TYPE`
        // and each sample name.
        let suffixes: &[&str] = match metric.metric_type() {
            MetricType::Counter => &["_total", "_created", ""],
            MetricType::Info => &["_info", ""],
            MetricType::Histogram => &["_bucket", "_sum", "_count", "_created", ""],
            _ => &[""],
        };
        let names: Vec<String> = suffixes.iter().map(|s| format!("{name}{s}")).collect();
        let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((taken, first)) = names
            .iter()
            .find_map(|n| inner.owners.get(n).map(|first| (n.clone(), first.clone())))
        {
            let collision = MetricCollision {
                name: taken,
                first,
                second: owner.to_owned(),
            };
            tracing::warn!(%collision, "metric not registered");
            inner.collisions.push(collision);
            return;
        }
        for exposed in names {
            inner.owners.insert(exposed, owner.to_owned());
        }
        inner.registry.register(name, help, metric);
    }

    /// Every name registered twice so far.
    #[must_use]
    pub fn collisions(&self) -> Vec<MetricCollision> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .collisions
            .clone()
    }

    /// The Prometheus text exposition of every metric.
    ///
    /// # Errors
    ///
    /// Formatting failed.
    pub fn encode(&self) -> Result<String, fmt::Error> {
        let mut text = String::new();
        prometheus_client::encoding::text::encode(
            &mut text,
            &self
                .0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .registry,
        )?;
        Ok(text)
    }
}

impl fmt::Debug for SharedMetrics {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SharedMetrics").finish_non_exhaustive()
    }
}

/// Registers a module's metrics as `stube_<module>_<name>` (hyphens become underscores).
#[derive(Clone)]
pub struct ModuleMetrics {
    module: String,
    prefix: String,
    shared: Arc<SharedMetrics>,
}

impl ModuleMetrics {
    /// Metrics for `module` in the server's `shared` registry.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn new(module: &str, shared: Arc<SharedMetrics>) -> Self {
        Self {
            module: module.to_owned(),
            prefix: format!("stube_{}", module.replace('-', "_")),
            shared,
        }
    }

    /// The name prefix, e.g. `stube_files`.
    #[must_use]
    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    /// Registers `metric` as `<prefix>_<name>`. A name another registration already
    /// exposes is not registered (and logged); registered during `start`, it also makes
    /// the server refuse to finish startup.
    pub fn register(&self, name: &str, help: &str, metric: impl Metric) {
        self.shared.register(
            &self.module,
            &format!("{}_{name}", self.prefix),
            help,
            metric,
        );
    }
}

impl fmt::Debug for ModuleMetrics {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModuleMetrics")
            .field("prefix", &self.prefix)
            .finish_non_exhaustive()
    }
}

/// One service, as `Arc<T>` behind `Any`.
type Service = Box<dyn Any + Send + Sync>;

struct Inner {
    module: &'static str,
    declared: Vec<&'static str>,
    config: serde_json::Value,
    metrics: ModuleMetrics,
    services: BTreeMap<&'static str, Service>,
    /// Always set once built; see [`ModuleCtxBuilder::build`].
    sealer: Option<Arc<dyn Sealer>>,
    /// Always set once built; see [`ModuleCtxBuilder::build`].
    household_modules: Option<Arc<dyn HouseholdModules>>,
    /// Always set once built; see [`ModuleCtxBuilder::build`].
    cursors: Option<Arc<dyn Cursors>>,
    /// Set by the host for modules that read their settings.
    settings: Option<Arc<dyn Settings>>,
    /// Set by the host for modules that keep instance settings.
    instance_settings: Option<Arc<dyn InstanceSettings>>,
    /// Set by the host; without it nobody has chosen a language.
    languages: Option<Arc<dyn Languages>>,
    /// Set by the host for modules that offer folders of the server's disks.
    server_folders: Option<Arc<dyn ServerFolders>>,
    /// Set by the host for modules that declare `blobs`.
    content: Option<Arc<dyn Content>>,
    /// Kept only when the module declares `db`; see [`ModuleCtxBuilder::changes`].
    changes: Option<Arc<dyn Changes>>,
}

/// A module's handle on the core, given to `Module::start`. Cheap to clone.
#[derive(Clone)]
pub struct ModuleCtx(Arc<Inner>);

impl ModuleCtx {
    /// The module's id.
    #[must_use]
    pub fn module_id(&self) -> &'static str {
        self.0.module
    }

    /// The module's `[modules.<id>]` section, without the `enabled` key.
    ///
    /// # Errors
    ///
    /// The section does not deserialize into `T`.
    pub fn config<T: DeserializeOwned>(&self) -> Result<T, ModuleConfigError> {
        T::deserialize(&self.0.config).map_err(|source| ModuleConfigError {
            module: self.0.module,
            source,
        })
    }

    /// The module's metrics.
    #[must_use]
    pub fn metrics(&self) -> &ModuleMetrics {
        &self.0.metrics
    }

    /// Which modules each household has on; a module's jobs and event
    /// handlers check it to skip households that turned the module off.
    #[must_use]
    pub fn household_modules(&self) -> &dyn HouseholdModules {
        match &self.0.household_modules {
            Some(modules) => modules.as_ref(),
            None => unreachable!("ModuleCtxBuilder::build requires household modules"),
        }
    }

    /// The language of the reader `principal`, for words that this module writes into an
    /// answer: the choice of the account, else the one that the request's headers `asked`
    /// want most, else English. It never fails.
    ///
    /// It can read the database, so ask once for each request, and answer with
    /// [`VARY_BY_LANGUAGE`](crate::language::VARY_BY_LANGUAGE).
    pub async fn reader_language(
        &self,
        principal: &crate::Principal,
        asked: &HeaderMap,
    ) -> Language {
        match &self.0.languages {
            Some(languages) => language::of_reader(languages.as_ref(), principal, asked).await,
            None => Language::asked_for(asked),
        }
    }

    /// The instance sealer, for values that must not be readable from a
    /// database dump.
    #[must_use]
    pub fn sealer(&self) -> &dyn Sealer {
        match &self.0.sealer {
            Some(sealer) => sealer.as_ref(),
            None => unreachable!("ModuleCtxBuilder::build requires a sealer"),
        }
    }

    /// The sealed pagination cursors (R30), for list operations.
    #[must_use]
    pub fn cursors(&self) -> &dyn Cursors {
        match &self.0.cursors {
            Some(cursors) => cursors.as_ref(),
            None => unreachable!("ModuleCtxBuilder::build requires cursors"),
        }
    }

    /// The module's effective household and account settings in `scope` (design D16).
    ///
    /// # Errors
    ///
    /// `internal` when the host provided no settings service or the database fails.
    pub fn settings<'a>(
        &'a self,
        scope: &'a TxScope,
    ) -> BoxFuture<'a, Result<EffectiveSettings, Problem>> {
        if let Some(settings) = &self.0.settings {
            settings.effective(scope)
        } else {
            tracing::error!("the host provided no settings service");
            Box::pin(async { Err(Problem::core(CoreProblem::Internal)) })
        }
    }

    /// The module's own instance settings document (files design D25); bound to the
    /// module, it reaches no other module's document.
    ///
    /// # Errors
    ///
    /// `internal` when the host provided no instance-settings service.
    pub fn instance_settings(&self) -> Result<&dyn InstanceSettings, Problem> {
        if let Some(settings) = &self.0.instance_settings {
            Ok(settings.as_ref())
        } else {
            tracing::error!("the host provided no instance-settings service");
            Err(Problem::core(CoreProblem::Internal))
        }
    }

    /// Whether the opened `folder` overlaps a folder the server keeps its own data in; see
    /// [`ServerFolders::overlap`]. `true` when it cannot be told, also when the host
    /// provided no such service.
    #[must_use]
    pub fn overlaps_server_folders(&self, folder: &std::fs::File) -> bool {
        if let Some(folders) = &self.0.server_folders {
            folders.overlap(folder)
        } else {
            tracing::error!("the host provided no server-folders service");
            true
        }
    }

    /// The service of `capability`, as the trait object `T` it was registered as.
    ///
    /// # Errors
    ///
    /// [`CapabilityError::NotDeclared`] (also logged as a warning) when the manifest does
    /// not declare `capability`.
    pub fn service<T: ?Sized + Send + Sync + 'static>(
        &self,
        capability: Capability,
    ) -> Result<&T, CapabilityError> {
        let name = self.require(capability)?;
        // The builder refuses to build without a service for each declared capability.
        self.0
            .services
            .get(name)
            .and_then(|s| s.downcast_ref::<Arc<T>>())
            .map(AsRef::as_ref)
            .ok_or(CapabilityError::WrongType {
                module: self.0.module,
                capability: name,
            })
    }

    /// `capability`'s name, or [`CapabilityError::NotDeclared`] (logged as a warning)
    /// when the manifest does not declare it.
    fn require(&self, capability: Capability) -> Result<&'static str, CapabilityError> {
        let name = capability.name();
        if self.0.declared.contains(&name) {
            return Ok(name);
        }
        let error = CapabilityError::NotDeclared {
            module: self.0.module,
            capability: name,
        };
        tracing::warn!(%error, "undeclared capability");
        Err(error)
    }

    /// The authorization engine; needs the `authz` capability.
    ///
    /// # Errors
    ///
    /// `internal` (the cause is logged) when the manifest does not declare `authz`.
    pub fn authz(&self) -> Result<&dyn Authz, Problem> {
        self.service::<dyn Authz>(Capability::Authz)
            .map_err(|error| {
                tracing::error!(%error, "authorization engine unavailable");
                Problem::core(CoreProblem::Internal)
            })
    }

    /// The jobs service, bound to this module.
    ///
    /// # Errors
    ///
    /// [`CapabilityError::NotDeclared`] unless the manifest declares `jobs`.
    pub fn jobs(&self) -> Result<&dyn Jobs, CapabilityError> {
        self.service::<dyn Jobs>(Capability::Jobs)
    }

    /// The blob store, bound to this module.
    ///
    /// # Errors
    ///
    /// [`CapabilityError::NotDeclared`] unless the manifest declares `blobs`.
    pub fn blobs(&self) -> Result<&dyn Blobs, CapabilityError> {
        self.service::<dyn Blobs>(Capability::Blobs)
    }

    /// Previews of the module's files, bound to this module.
    ///
    /// # Errors
    ///
    /// [`CapabilityError::NotDeclared`] unless the manifest declares `thumbnails`.
    pub fn thumbnails(&self) -> Result<&dyn Thumbnails, CapabilityError> {
        self.service::<dyn Thumbnails>(Capability::Thumbnails)
    }

    /// The dates that other modules offer.
    ///
    /// # Errors
    ///
    /// [`CapabilityError::NotDeclared`] unless the manifest declares `dates`.
    pub fn dates(&self) -> Result<&dyn Dates, CapabilityError> {
        self.service::<dyn Dates>(Capability::Dates)
    }

    /// Reads other modules' objects by global ID (files design D15), bound to this
    /// module; needs the `blobs` capability.
    ///
    /// # Errors
    ///
    /// [`CapabilityError::NotDeclared`] unless the manifest declares `blobs`;
    /// [`CapabilityError::WrongType`] when the host provided no content service (which
    /// [`ModuleCtxBuilder::build`] refuses).
    pub fn content(&self) -> Result<&dyn Content, CapabilityError> {
        let capability = self.require(Capability::Blobs)?;
        // `build` refuses a `blobs` module without a content service.
        self.0.content.as_deref().ok_or(CapabilityError::WrongType {
            module: self.0.module,
            capability,
        })
    }

    /// Outbound HTTP requests, bound on the host to this module's declarations.
    ///
    /// # Errors
    ///
    /// [`CapabilityError::NotDeclared`] unless the manifest declares `http_outbound`;
    /// [`CapabilityError::WrongType`] when the host provided no outbound HTTP service.
    pub fn http_outbound(&self) -> Result<&dyn HttpOutbound, CapabilityError> {
        self.service::<dyn HttpOutbound>(Capability::HttpOutbound(crate::Hosts::Any))
    }

    /// Notifications, bound to this module: it refuses another module's kinds.
    ///
    /// # Errors
    ///
    /// [`CapabilityError::NotDeclared`] unless the manifest declares `notify`;
    /// [`CapabilityError::WrongType`] when the host provided no notification service.
    pub fn notify(&self) -> Result<&dyn Notify, CapabilityError> {
        self.service::<dyn Notify>(Capability::Notify)
    }

    /// Structured collections bound to this module.
    ///
    /// # Errors
    /// Returns [`CapabilityError::NotDeclared`] unless the manifest declares `records`.
    pub fn records(&self) -> Result<&dyn crate::records::Records, CapabilityError> {
        self.service(Capability::Records)
    }

    /// [`Self::records`] as a handle of its own, for a host that lends it to a component.
    ///
    /// # Errors
    /// Returns [`CapabilityError::NotDeclared`] unless the manifest declares `records`.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    pub fn shared_records(&self) -> Result<Arc<dyn crate::records::Records>, CapabilityError> {
        let name = self.require(Capability::Records)?;
        self.0
            .services
            .get(name)
            .and_then(|service| service.downcast_ref::<Arc<dyn crate::records::Records>>())
            .cloned()
            .ok_or(CapabilityError::WrongType {
                module: self.0.module,
                capability: name,
            })
    }

    /// Host-owned comparison approvals.
    ///
    /// # Errors
    /// Returns [`CapabilityError::NotDeclared`] unless the manifest declares
    /// `record-comparisons`, and [`CapabilityError::WrongType`] when the host provided
    /// no approval service.
    pub fn comparison_approvals(&self) -> Result<&dyn ComparisonApprovals, CapabilityError> {
        self.service::<dyn ComparisonApprovals>(Capability::RecordComparisons)
    }

    /// The module's scratch directory (music design D16).
    ///
    /// # Errors
    ///
    /// [`CapabilityError::NotDeclared`] unless the manifest declares `scratch`.
    pub fn scratch(&self) -> Result<&dyn Scratch, CapabilityError> {
        self.service::<dyn Scratch>(Capability::Scratch)
    }

    /// The change log of the module's collections (`<module>/…`) behind `/changes`
    /// (R31); needs the `db` capability, whose transactions it records in.
    ///
    /// # Errors
    ///
    /// [`CapabilityError::NotDeclared`] unless the manifest declares `db`;
    /// [`CapabilityError::WrongType`] when the host provided no change log.
    pub fn changes(&self) -> Result<&dyn Changes, CapabilityError> {
        let capability = self.require(Capability::Db)?;
        self.0.changes.as_deref().ok_or(CapabilityError::WrongType {
            module: self.0.module,
            capability,
        })
    }

    /// The events service, bound to this module.
    ///
    /// # Errors
    ///
    /// [`CapabilityError::NotDeclared`] unless the manifest declares `events`.
    pub fn events(&self) -> Result<&dyn Events, CapabilityError> {
        self.service::<dyn Events>(Capability::Events)
    }

    /// The activity service, bound to this module: it refuses activities about another
    /// module's object before the service sees them (search-and-activity D1).
    ///
    /// # Errors
    ///
    /// [`CapabilityError::NotDeclared`] unless the manifest declares `activity`;
    /// [`CapabilityError::WrongType`] when the host provided no activity service.
    pub fn activity(&self) -> Result<&dyn Activity, CapabilityError> {
        self.service::<dyn Activity>(Capability::Activity)
    }

    /// The search service, bound to this module: it refuses documents and ids of other
    /// modules before the service sees them (search-and-activity D1).
    ///
    /// # Errors
    ///
    /// [`CapabilityError::NotDeclared`] unless the manifest declares `search`;
    /// [`CapabilityError::WrongType`] when the host provided no search service.
    pub fn search(&self) -> Result<&dyn Search, CapabilityError> {
        self.service::<dyn Search>(Capability::Search)
    }

    /// A transaction in `scope`'s household; needs the `db` capability.
    pub fn begin<'a>(&'a self, scope: &'a TxScope) -> BoxFuture<'a, Result<HouseholdTx, Problem>> {
        match self.service::<dyn TxSource>(Capability::Db) {
            Ok(source) => source.begin(scope),
            Err(error) => {
                tracing::error!(%error, "household transaction unavailable");
                Box::pin(async { Err(Problem::core(CoreProblem::Internal)) })
            }
        }
    }
}

impl fmt::Debug for ModuleCtx {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModuleCtx")
            .field("module", &self.0.module)
            .field("declared", &self.0.declared)
            .finish_non_exhaustive()
    }
}

/// The host's cursors with every operation qualified by the module id (`<module>/<op>`;
/// module ids hold no `/`).
struct ModuleCursors {
    module: &'static str,
    cursors: Arc<dyn Cursors>,
}

impl Cursors for ModuleCursors {
    fn seal(
        &self,
        principal: &crate::Principal,
        op: &str,
        query_fp: [u8; 32],
        keyset: &serde_json::Value,
    ) -> Result<String, Problem> {
        let op = format!("{}/{op}", self.module);
        self.cursors.seal(principal, &op, query_fp, keyset)
    }

    fn open(
        &self,
        principal: &crate::Principal,
        op: &str,
        query_fp: [u8; 32],
        cursor: &str,
    ) -> Result<serde_json::Value, Problem> {
        let op = format!("{}/{op}", self.module);
        self.cursors.open(principal, &op, query_fp, cursor)
    }
}

/// The host's change log, limited to the module's own collections (`<module>/…`), so a
/// module never records to or reads another's.
struct ModuleChanges {
    module: &'static str,
    changes: Arc<dyn Changes>,
}

impl ModuleChanges {
    fn own(&self, collection: &str) -> Result<(), Problem> {
        if collection
            .strip_prefix(self.module)
            .is_some_and(|rest| rest.starts_with('/'))
        {
            Ok(())
        } else {
            tracing::error!(
                module = self.module,
                collection,
                "a module used another module's change collection"
            );
            Err(Problem::core(CoreProblem::Internal))
        }
    }
}

impl Changes for ModuleChanges {
    fn record<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        collection: &'a str,
        changes: &'a [(crate::GlobalId, crate::ChangeKind)],
    ) -> BoxFuture<'a, Result<(), Problem>> {
        match self.own(collection) {
            Ok(()) => self.changes.record(tx, collection, changes),
            Err(problem) => refused(problem),
        }
    }

    fn state<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        principal: &'a crate::Principal,
        collection: &'a str,
    ) -> BoxFuture<'a, Result<crate::SyncState, Problem>> {
        match self.own(collection) {
            Ok(()) => self.changes.state(tx, principal, collection),
            Err(problem) => refused(problem),
        }
    }

    fn since<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        principal: &'a crate::Principal,
        collection: &'a str,
        state: &'a crate::SyncState,
        max_changes: u32,
        filter: &'a dyn crate::ChangeFilter,
    ) -> BoxFuture<'a, Result<crate::ChangeSet, Problem>> {
        match self.own(collection) {
            Ok(()) => self
                .changes
                .since(tx, principal, collection, state, max_changes, filter),
            Err(problem) => refused(problem),
        }
    }
}

/// A future that fails with `problem`.
fn refused<'a, T: Send + 'a>(problem: Problem) -> BoxFuture<'a, Result<T, Problem>> {
    Box::pin(async { Err(problem) })
}

/// Builds a [`ModuleCtx`] for one module; used by the host.
#[doc(hidden)]
pub struct ModuleCtxBuilder {
    inner: Inner,
}

impl ModuleCtxBuilder {
    /// A builder for the module described by `manifest`, with its configuration section.
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn new(
        manifest: &crate::Manifest,
        mut section: serde_json::Value,
        metrics: ModuleMetrics,
    ) -> Self {
        if section.is_null() {
            // No `[modules.<id>]` table: the module's defaults apply.
            section = serde_json::Value::Object(serde_json::Map::new());
        }
        if let Some(table) = section.as_object_mut() {
            table.remove("enabled");
        }
        Self {
            inner: Inner {
                module: manifest.id,
                declared: manifest.capabilities.iter().map(Capability::name).collect(),
                config: section,
                metrics,
                services: BTreeMap::new(),
                sealer: None,
                household_modules: None,
                cursors: None,
                settings: None,
                instance_settings: None,
                languages: None,
                server_folders: None,
                content: None,
                changes: None,
            },
        }
    }

    /// Registers the service of `capability`, read back as `T`; name the trait object
    /// (`service::<dyn Blobs>(…)`) so accessors find it. A service for a capability the
    /// module did not declare is dropped.
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn service<T: ?Sized + Send + Sync + 'static>(
        mut self,
        capability: Capability,
        service: Arc<T>,
    ) -> Self {
        let name = capability.name();
        if self.inner.declared.contains(&name) {
            self.inner.services.insert(name, Box::new(service));
        }
        self
    }

    /// Registers the instance sealer; every module gets it.
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn sealer(mut self, sealer: Arc<dyn Sealer>) -> Self {
        self.inner.sealer = Some(sealer);
        self
    }

    /// Registers the household module choices; every module gets them.
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn household_modules(mut self, modules: Arc<dyn HouseholdModules>) -> Self {
        self.inner.household_modules = Some(modules);
        self
    }

    /// Registers the settings service, bound to this module; the host gives every
    /// module one.
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn settings(mut self, settings: Arc<dyn Settings>) -> Self {
        self.inner.settings = Some(settings);
        self
    }

    /// Registers the instance settings service, bound to this module; the host gives
    /// every module one.
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn instance_settings(mut self, settings: Arc<dyn InstanceSettings>) -> Self {
        self.inner.instance_settings = Some(settings);
        self
    }

    /// Registers the languages that people chose; the host gives every module them.
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn languages(mut self, languages: Arc<dyn Languages>) -> Self {
        self.inner.languages = Some(languages);
        self
    }

    /// Registers the check for the server's own folders; the host gives every module one.
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn server_folders(mut self, folders: Arc<dyn ServerFolders>) -> Self {
        self.inner.server_folders = Some(folders);
        self
    }

    /// Registers the pagination cursors; every module gets them, bound to the module so
    /// one module's cursor never opens in another's list.
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn cursors(mut self, cursors: Arc<dyn Cursors>) -> Self {
        self.inner.cursors = Some(Arc::new(ModuleCursors {
            module: self.inner.module,
            cursors,
        }));
        self
    }

    /// Registers the content service, kept only when the module declares `blobs`. The
    /// host passes a handle bound to this module, as for `blobs`: the service checks the
    /// calling module's subscribers and declarations.
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn content(mut self, content: Arc<dyn Content>) -> Self {
        if self.inner.declared.contains(&Capability::Blobs.name()) {
            self.inner.content = Some(content);
        }
        self
    }

    /// Registers the activity service, kept only when the module declares `activity`
    /// and bound to the module: it refuses activities about other modules' objects (D1).
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn activity(mut self, activity: Arc<dyn Activity>) -> Self {
        if self.inner.declared.contains(&Capability::Activity.name()) {
            let bound: Arc<dyn Activity> =
                Arc::new(ModuleActivity::new(self.inner.module, activity));
            self.inner
                .services
                .insert(Capability::Activity.name(), Box::new(bound));
        }
        self
    }

    /// Registers the search service, kept only when the module declares `search` and
    /// bound to the module: it refuses documents and ids outside `<module>` (D1).
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn search(mut self, search: Arc<dyn Search>) -> Self {
        if self.inner.declared.contains(&Capability::Search.name()) {
            let bound: Arc<dyn Search> = Arc::new(ModuleSearch::new(self.inner.module, search));
            self.inner
                .services
                .insert(Capability::Search.name(), Box::new(bound));
        }
        self
    }

    /// Registers the notification service, kept only when the module declares `notify`
    /// and bound to the module: it refuses kinds outside `<module>`.
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn notify(mut self, notify: Arc<dyn Notify>) -> Self {
        if self.inner.declared.contains(&Capability::Notify.name()) {
            let bound: Arc<dyn Notify> = Arc::new(ModuleNotify::new(self.inner.module, notify));
            self.inner
                .services
                .insert(Capability::Notify.name(), Box::new(bound));
        }
        self
    }

    /// Registers the change log, kept only when the module declares `db` and bound to
    /// the module: it refuses collections outside `<module>`.
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn changes(mut self, changes: Arc<dyn Changes>) -> Self {
        if self.inner.declared.contains(&Capability::Db.name()) {
            self.inner.changes = Some(Arc::new(ModuleChanges {
                module: self.inner.module,
                changes,
            }));
        }
        self
    }

    /// Registers the database for the `db` capability.
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn tx_source(self, source: Arc<dyn TxSource>) -> Self {
        self.service::<dyn TxSource>(Capability::Db, source)
    }

    /// The context.
    ///
    /// # Errors
    ///
    /// [`MissingService`] for the first declared capability without a service,
    /// for `content` when the module declares `blobs` without a content service, or
    /// for `sealer`, `household_modules` or `cursors` when that service was not
    /// registered.
    pub fn build(self) -> Result<ModuleCtx, MissingService> {
        if let Some(missing) = self
            .inner
            .declared
            .iter()
            .find(|name| !self.inner.services.contains_key(*name))
        {
            return Err(MissingService {
                module: self.inner.module,
                capability: missing,
            });
        }
        if self.inner.services.contains_key(Capability::Blobs.name())
            && self.inner.content.is_none()
        {
            return Err(MissingService {
                module: self.inner.module,
                capability: "content",
            });
        }
        if self.inner.sealer.is_none() {
            return Err(MissingService {
                module: self.inner.module,
                capability: "sealer",
            });
        }
        if self.inner.household_modules.is_none() {
            return Err(MissingService {
                module: self.inner.module,
                capability: "household_modules",
            });
        }
        if self.inner.cursors.is_none() {
            return Err(MissingService {
                module: self.inner.module,
                capability: "cursors",
            });
        }
        Ok(ModuleCtx(Arc::new(self.inner)))
    }
}

impl fmt::Debug for ModuleCtxBuilder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModuleCtxBuilder")
            .field("module", &self.inner.module)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blobs::{
        BlobError, BlobHash, BlobMeta, BlobRead, ByteRange, ByteStream, Grant, PutReceipt,
    };
    use crate::ids::AccountId;
    use crate::notify::{NewNotification, NotifyError, SendOutcome, SubjectRead};
    use crate::{Manifest, Module};

    struct NoSealer;

    impl crate::sealer::KeyOps for NoSealer {
        fn seal(&self, _: &[u8], _: &[u8]) -> Result<Vec<u8>, crate::sealer::SealError> {
            Err(crate::sealer::SealError::Failed)
        }
        fn open(&self, _: &[u8], _: &[u8]) -> Result<Vec<u8>, crate::sealer::SealError> {
            Err(crate::sealer::SealError::Invalid)
        }
        fn mac(&self, _: &[u8]) -> Vec<u8> {
            Vec::new()
        }
        fn verify_mac(&self, _: &[u8], _: &[u8]) -> bool {
            false
        }
    }

    impl Sealer for NoSealer {
        fn seal(&self, _: &str, _: &[u8], _: &[u8]) -> Result<Vec<u8>, crate::sealer::SealError> {
            Err(crate::sealer::SealError::Failed)
        }
        fn open(&self, _: &str, _: &[u8], _: &[u8]) -> Result<Vec<u8>, crate::sealer::SealError> {
            Err(crate::sealer::SealError::Invalid)
        }
        fn derive(&self, _: &str, _: &[u8]) -> crate::sealer::DerivedKey {
            crate::sealer::DerivedKey::new(Arc::new(NoSealer))
        }
    }

    fn test_sealer() -> Arc<dyn Sealer> {
        Arc::new(NoSealer)
    }

    struct NoModules;

    impl HouseholdModules for NoModules {
        fn is_enabled<'a>(
            &'a self,
            _: crate::HouseholdId,
            _: &'a str,
        ) -> BoxFuture<'a, Result<bool, Problem>> {
            Box::pin(async { Ok(false) })
        }

        fn enabled_set(
            &self,
            _: crate::HouseholdId,
        ) -> BoxFuture<'_, Result<std::collections::BTreeSet<String>, Problem>> {
            Box::pin(async { Ok(std::collections::BTreeSet::new()) })
        }
    }

    fn test_household_modules() -> Arc<dyn HouseholdModules> {
        Arc::new(NoModules)
    }

    struct NoCursors;

    impl Cursors for NoCursors {
        fn seal(
            &self,
            _: &crate::Principal,
            _: &str,
            _: [u8; 32],
            _: &serde_json::Value,
        ) -> Result<String, Problem> {
            Err(Problem::core(CoreProblem::Internal))
        }
        fn open(
            &self,
            _: &crate::Principal,
            _: &str,
            _: [u8; 32],
            _: &str,
        ) -> Result<serde_json::Value, Problem> {
            Err(Problem::core(CoreProblem::Validation))
        }
    }

    fn test_cursors() -> Arc<dyn Cursors> {
        Arc::new(NoCursors)
    }

    struct ContextOnlyModule;

    impl Module for ContextOnlyModule {
        fn manifest(&self) -> Manifest {
            Manifest::new("notes", "0.1.0")
        }
    }

    #[test]
    fn worker_context_ready_defaults_to_noop() {
        let context = ModuleCtxBuilder::new(
            &ContextOnlyModule.manifest(),
            serde_json::Value::Null,
            metrics("notes"),
        )
        .sealer(test_sealer())
        .household_modules(test_household_modules())
        .cursors(test_cursors())
        .build()
        .unwrap();

        assert!(ContextOnlyModule.worker_context_ready(context).is_ok());
    }

    #[test]
    fn a_folder_overlaps_while_nobody_can_tell() {
        struct Nothing;
        impl ServerFolders for Nothing {
            fn overlap(&self, _: &std::fs::File) -> bool {
                false
            }
        }
        let builder = || {
            ModuleCtxBuilder::new(
                &ContextOnlyModule.manifest(),
                serde_json::Value::Null,
                metrics("notes"),
            )
            .sealer(test_sealer())
            .household_modules(test_household_modules())
            .cursors(test_cursors())
        };
        let folder = std::fs::File::open(".").unwrap();
        assert!(builder().build().unwrap().overlaps_server_folders(&folder));
        let told = builder().server_folders(Arc::new(Nothing)).build().unwrap();
        assert!(!told.overlaps_server_folders(&folder));
    }

    #[test]
    fn builder_fails_without_household_modules() {
        let manifest = Manifest::new("files", "0.1.0");
        let error = ModuleCtxBuilder::new(&manifest, serde_json::Value::Null, metrics("files"))
            .sealer(test_sealer())
            .build()
            .unwrap_err();
        assert_eq!(error.capability, "household_modules");
    }

    #[test]
    fn builder_fails_without_a_sealer() {
        let manifest = Manifest::new("files", "0.1.0");
        let error = ModuleCtxBuilder::new(&manifest, serde_json::Value::Null, metrics("files"))
            .build()
            .unwrap_err();
        assert_eq!(error.capability, "sealer");
    }

    fn metrics(module: &str) -> ModuleMetrics {
        ModuleMetrics::new(module, Arc::default())
    }

    trait Named: Send + Sync {
        fn name(&self) -> &'static str;
    }

    struct MemoryBlobs;

    impl Named for MemoryBlobs {
        fn name(&self) -> &'static str {
            "memory"
        }
    }

    #[derive(Debug, serde::Deserialize, PartialEq)]
    #[serde(deny_unknown_fields)]
    struct FilesConfig {
        root: String,
    }

    #[derive(Debug, Default, serde::Deserialize, PartialEq)]
    #[serde(default)]
    struct Optional {
        limit: u32,
    }

    #[test]
    fn module_reads_only_its_section_without_enabled() {
        let manifest = Manifest::new("files", "0.1.0").contract("^1");
        let section = serde_json::json!({"enabled": true, "root": "/srv/files"});

        let ctx = ModuleCtxBuilder::new(&manifest, section, metrics("files"))
            .sealer(test_sealer())
            .household_modules(test_household_modules())
            .cursors(test_cursors())
            .sealer(test_sealer())
            .household_modules(test_household_modules())
            .cursors(test_cursors())
            .build()
            .unwrap();

        assert_eq!(ctx.module_id(), "files");
        assert_eq!(
            ctx.config::<FilesConfig>().unwrap(),
            FilesConfig {
                root: "/srv/files".into()
            }
        );
        let error = ModuleCtxBuilder::new(
            &manifest,
            serde_json::json!({"rot": "/x"}),
            metrics("files"),
        )
        .sealer(test_sealer())
        .household_modules(test_household_modules())
        .cursors(test_cursors())
        .build()
        .unwrap()
        .config::<FilesConfig>()
        .unwrap_err();
        assert!(error.to_string().contains("modules.files"), "{error}");

        // Without a section the module's defaults apply.
        let ctx = ModuleCtxBuilder::new(&manifest, serde_json::Value::Null, metrics("files"))
            .sealer(test_sealer())
            .household_modules(test_household_modules())
            .cursors(test_cursors())
            .sealer(test_sealer())
            .household_modules(test_household_modules())
            .cursors(test_cursors())
            .build()
            .unwrap();
        assert_eq!(ctx.config::<Optional>().unwrap(), Optional::default());
    }

    #[test]
    fn undeclared_capability_accessor_errors() {
        let manifest = Manifest::new("notes", "0.1.0")
            .contract("^1")
            .capabilities(&[Capability::Blobs]);
        let ctx = ModuleCtxBuilder::new(&manifest, serde_json::Value::Null, metrics("notes"))
            .service::<dyn Named>(Capability::Blobs, Arc::new(MemoryBlobs))
            .content(Arc::new(NoContent))
            .sealer(test_sealer())
            .household_modules(test_household_modules())
            .cursors(test_cursors())
            .sealer(test_sealer())
            .household_modules(test_household_modules())
            .cursors(test_cursors())
            .build()
            .unwrap();

        assert_eq!(
            ctx.service::<dyn Named>(Capability::Blobs).unwrap().name(),
            "memory"
        );
        let error = ctx
            .service::<dyn Named>(Capability::Search)
            .map(|_| ())
            .unwrap_err();
        assert_eq!(
            error,
            CapabilityError::NotDeclared {
                module: "notes",
                capability: "search",
            }
        );
        assert!(error.to_string().contains("`notes`") && error.to_string().contains("`search`"));
    }

    #[test]
    fn events_without_capability_errors() {
        let manifest = Manifest::new("notes", "0.1.0").contract("^1");
        let ctx = ModuleCtxBuilder::new(&manifest, serde_json::Value::Null, metrics("notes"))
            .sealer(test_sealer())
            .household_modules(test_household_modules())
            .cursors(test_cursors())
            .build()
            .unwrap();

        let error = ctx.events().map(|_| ()).unwrap_err();
        assert_eq!(
            error,
            CapabilityError::NotDeclared {
                module: "notes",
                capability: "events",
            }
        );
        let error = ctx.jobs().map(|_| ()).unwrap_err();
        assert_eq!(
            error,
            CapabilityError::NotDeclared {
                module: "notes",
                capability: "jobs",
            }
        );
    }

    /// Records nothing and stores every notification it is given.
    struct Sends;

    impl Notify for Sends {
        fn send<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: NewNotification,
        ) -> BoxFuture<'a, Result<SendOutcome, NotifyError>> {
            Box::pin(async { Ok(SendOutcome::Suppressed) })
        }

        fn mark_subject_read<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: SubjectRead,
        ) -> BoxFuture<'a, Result<u64, NotifyError>> {
            Box::pin(async { Ok(0) })
        }
    }

    fn notify_ctx(capabilities: &'static [Capability]) -> ModuleCtx {
        let manifest = Manifest::new("photos", "0.1.0")
            .contract("^1")
            .capabilities(capabilities);
        ModuleCtxBuilder::new(&manifest, serde_json::Value::Null, metrics("photos"))
            .sealer(test_sealer())
            .household_modules(test_household_modules())
            .cursors(test_cursors())
            .notify(Arc::new(Sends))
            .build()
            .unwrap()
    }

    #[test]
    fn missing_capability_gets_no_handle() {
        assert!(matches!(
            notify_ctx(&[]).records(),
            Err(CapabilityError::NotDeclared {
                capability: "records",
                ..
            })
        ));
    }

    #[test]
    fn http_outbound_without_capability_is_capability_error() {
        let manifest = Manifest::new("calendar", "0.1.0").contract("^1");
        let ctx = ModuleCtxBuilder::new(&manifest, serde_json::Value::Null, metrics("calendar"))
            .sealer(test_sealer())
            .household_modules(test_household_modules())
            .cursors(test_cursors())
            .build()
            .unwrap();

        let error = ctx.http_outbound().map(|_| ()).unwrap_err();

        assert_eq!(
            error,
            CapabilityError::NotDeclared {
                module: "calendar",
                capability: "http_outbound",
            }
        );
    }

    #[test]
    fn notify_without_capability_is_capability_error() {
        let error = notify_ctx(&[]).notify().map(|_| ()).unwrap_err();
        assert_eq!(
            error,
            CapabilityError::NotDeclared {
                module: "photos",
                capability: "notify",
            }
        );
    }

    #[test]
    fn subject_read_is_bound_to_module_id() {
        let bound = ModuleNotify::new("photos", Arc::new(Sends));
        let subject = "stube:files:folder:0190aa00-0000-7000-8000-000000000001"
            .parse()
            .unwrap();
        let mut read = SubjectRead::new(AccountId::new(), subject);
        read.module = "files".to_owned();

        assert_eq!(bound.bind(read).module, "photos");
    }

    #[test]
    fn notify_handle_is_bound_to_module_id() {
        let ctx = notify_ctx(&[Capability::Notify]);
        assert!(ctx.notify().is_ok());
        let bound = ModuleNotify::new(ctx.module_id(), Arc::new(Sends));
        let to = AccountId::new();
        assert_eq!(
            bound.check(&NewNotification::new(to, "files.folder-shared", "t")),
            Err(NotifyError::UnknownKind)
        );
        assert_eq!(
            bound.check(&NewNotification::new(to, "photos.album-photos", "t")),
            Ok(())
        );
    }

    #[tokio::test]
    async fn begin_without_db_capability_fails() {
        let manifest = Manifest::new("notes", "0.1.0").contract("^1");
        let ctx = ModuleCtxBuilder::new(&manifest, serde_json::Value::Null, metrics("notes"))
            .sealer(test_sealer())
            .household_modules(test_household_modules())
            .cursors(test_cursors())
            .sealer(test_sealer())
            .household_modules(test_household_modules())
            .cursors(test_cursors())
            .build()
            .unwrap();
        let scope = TxScope::for_job(crate::HouseholdId::new(), "x");

        let problem = ctx.begin(&scope).await.unwrap_err();

        assert_eq!(problem.type_uri(), "urn:stube:problem:internal");
    }

    struct DenyAll;

    impl Authz for DenyAll {
        fn check<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a crate::Principal,
            _: &'a str,
            _: &'a crate::ObjectRef,
        ) -> BoxFuture<'a, Result<bool, crate::AuthzError>> {
            Box::pin(async { Ok(false) })
        }
        fn check_batch<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a crate::Principal,
            _: &'a str,
            objects: &'a [crate::ObjectRef],
        ) -> BoxFuture<'a, Result<Vec<bool>, crate::AuthzError>> {
            Box::pin(async { Ok(vec![false; objects.len()]) })
        }
        fn access<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a crate::Principal,
            _: &'a str,
            _: &'a crate::ObjectRef,
        ) -> BoxFuture<'a, Result<crate::Access, crate::AuthzError>> {
            Box::pin(async { Ok(crate::Access::NotFound) })
        }
        fn list_objects<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a crate::Principal,
            _: &'a str,
            _: &'a str,
            _: Option<&'a str>,
            _: u16,
        ) -> BoxFuture<'a, Result<crate::ListedObjects, crate::AuthzError>> {
            Box::pin(async { Ok(crate::ListedObjects::default()) })
        }
        fn list_subjects<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a crate::ObjectRef,
            _: &'a str,
        ) -> BoxFuture<'a, Result<Vec<crate::SubjectRef>, crate::AuthzError>> {
            Box::pin(async { Ok(Vec::new()) })
        }
        fn write<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a crate::Principal,
            _: &'a [crate::TupleWrite],
            _: &'a [crate::TupleKey],
        ) -> BoxFuture<'a, Result<(), crate::AuthzError>> {
            Box::pin(async { Err(crate::AuthzError::Forbidden) })
        }
        fn remove_object<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a crate::Principal,
            _: &'a crate::ObjectRef,
        ) -> BoxFuture<'a, Result<(), crate::AuthzError>> {
            Box::pin(async { Ok(()) })
        }
        fn acl_epoch<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
        ) -> BoxFuture<'a, Result<u64, crate::AuthzError>> {
            Box::pin(async { Ok(0) })
        }
        fn check_removed<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a crate::Principal,
            _: &'a str,
            objects: &'a [crate::ObjectRef],
        ) -> BoxFuture<'a, Result<Vec<bool>, crate::AuthzError>> {
            Box::pin(async { Ok(vec![false; objects.len()]) })
        }
    }

    /// Cursors that record the operations they are asked for.
    #[derive(Default)]
    struct RecordedOps(Mutex<Vec<String>>);

    impl Cursors for RecordedOps {
        fn seal(
            &self,
            _: &crate::Principal,
            op: &str,
            _: [u8; 32],
            _: &serde_json::Value,
        ) -> Result<String, Problem> {
            self.0.lock().unwrap().push(op.to_owned());
            Ok(String::new())
        }
        fn open(
            &self,
            _: &crate::Principal,
            op: &str,
            _: [u8; 32],
            _: &str,
        ) -> Result<serde_json::Value, Problem> {
            self.0.lock().unwrap().push(op.to_owned());
            Ok(serde_json::Value::Null)
        }
    }

    #[test]
    fn cursors_are_bound_to_the_module() {
        let recorded = Arc::new(RecordedOps::default());
        let manifest = Manifest::new("notes", "0.1.0").contract("^1");
        let ctx = ModuleCtxBuilder::new(&manifest, serde_json::Value::Null, metrics("notes"))
            .sealer(test_sealer())
            .household_modules(test_household_modules())
            .cursors(recorded.clone())
            .build()
            .unwrap();
        let principal = crate::Principal::mint(
            crate::PrincipalKind::User,
            crate::Jti::new("t"),
            crate::Scopes::default(),
        );

        ctx.cursors()
            .seal(&principal, "list", [0; 32], &serde_json::Value::Null)
            .unwrap();
        ctx.cursors().open(&principal, "list", [0; 32], "").unwrap();

        assert_eq!(*recorded.0.lock().unwrap(), ["notes/list", "notes/list"]);
    }

    #[test]
    fn builder_fails_without_cursors() {
        let manifest = Manifest::new("files", "0.1.0");
        let error = ModuleCtxBuilder::new(&manifest, serde_json::Value::Null, metrics("files"))
            .sealer(test_sealer())
            .household_modules(test_household_modules())
            .build()
            .unwrap_err();
        assert_eq!(error.capability, "cursors");
    }

    #[test]
    fn authz_without_capability_is_error() {
        let build = |manifest: &Manifest| {
            ModuleCtxBuilder::new(manifest, serde_json::Value::Null, metrics("notes"))
                .service::<dyn Authz>(Capability::Authz, Arc::new(DenyAll))
                .sealer(test_sealer())
                .household_modules(test_household_modules())
                .cursors(test_cursors())
                .build()
                .unwrap()
        };

        let undeclared = build(&Manifest::new("notes", "0.1.0").contract("^1"));
        let problem = undeclared.authz().map(|_| ()).unwrap_err();
        assert_eq!(problem.type_uri(), "urn:stube:problem:internal");

        let declared = build(
            &Manifest::new("notes", "0.1.0")
                .contract("^1")
                .capabilities(&[Capability::Authz]),
        );
        assert!(declared.authz().is_ok());
    }

    #[test]
    fn builder_fails_when_a_required_service_is_missing() {
        let manifest = Manifest::new("calendar", "0.1.0")
            .contract("^1")
            .capabilities(&[Capability::Blobs, Capability::Db]);

        let error = ModuleCtxBuilder::new(&manifest, serde_json::Value::Null, metrics("calendar"))
            .service::<dyn Named>(Capability::Blobs, Arc::new(MemoryBlobs))
            .sealer(test_sealer())
            .household_modules(test_household_modules())
            .cursors(test_cursors())
            .sealer(test_sealer())
            .household_modules(test_household_modules())
            .cursors(test_cursors())
            .build()
            .unwrap_err();

        assert_eq!(
            error,
            MissingService {
                module: "calendar",
                capability: "db",
            }
        );
    }

    #[test]
    fn module_metrics_are_prefixed() {
        let shared = Arc::new(SharedMetrics::default());
        let metrics = ModuleMetrics::new("photo-tags", Arc::clone(&shared));
        metrics.register(
            "tagged",
            "Photos tagged",
            prometheus_client::metrics::counter::Counter::<u64>::default(),
        );

        let text = shared.encode().unwrap();
        assert!(text.contains("stube_photo_tags_tagged_total"), "{text}");
    }

    #[test]
    fn colliding_exposed_names_are_recorded() {
        let shared = Arc::new(SharedMetrics::default());
        let counter = prometheus_client::metrics::counter::Counter::<u64>::default;
        ModuleMetrics::new("a", Arc::clone(&shared)).register("b_x", "", counter());
        ModuleMetrics::new("a-b", Arc::clone(&shared)).register("x", "", counter());

        assert_eq!(
            shared.collisions(),
            [MetricCollision {
                name: "stube_a_b_x_total".into(),
                first: "a".into(),
                second: "a-b".into(),
            }]
        );

        // Family names and the samples of other types clash too.
        let shared = Arc::new(SharedMetrics::default());
        let gauge = prometheus_client::metrics::gauge::Gauge::<i64>::default;
        ModuleMetrics::new("a", Arc::clone(&shared)).register("b_x", "", gauge());
        ModuleMetrics::new("a-b", Arc::clone(&shared)).register("x", "", counter());
        let histogram = || prometheus_client::metrics::histogram::Histogram::new([1.0]);
        ModuleMetrics::new("files", Arc::clone(&shared)).register("latency", "", histogram());
        ModuleMetrics::new("files", Arc::clone(&shared)).register("latency_count", "", gauge());
        let names: Vec<String> = shared.collisions().into_iter().map(|c| c.name).collect();
        assert_eq!(names, ["stube_a_b_x", "stube_files_latency_count"]);
    }

    /// A blob store whose `put` reports the module it was bound to in its receipt. The
    /// SDK half of the binding: `ctx.blobs()` hands each module the handle registered for
    /// it. Registering one handle per module id is the host's half, added and
    /// tested with the server's `Blobs` implementation (blob-storage task 4.6).
    struct BoundBlobs(&'static str);

    impl Blobs for BoundBlobs {
        fn put<'a>(
            &'a self,
            scope: &'a TxScope,
            _: ByteStream,
            _: Option<BlobHash>,
            _: Option<&'a str>,
        ) -> BoxFuture<'a, Result<(BlobMeta, PutReceipt), BlobError>> {
            let hash = BlobHash::from_bytes([7; 32]);
            let meta = BlobMeta::new(hash, 0, [0; 32], None, time::OffsetDateTime::UNIX_EPOCH);
            let receipt = PutReceipt::mint(hash, scope.household(), self.0);
            Box::pin(async move { Ok((meta, receipt)) })
        }
        fn read<'a>(
            &'a self,
            _: &'a TxScope,
            _: &'a crate::GlobalId,
            _: &'a BlobHash,
            _: ByteRange,
        ) -> BoxFuture<'a, Result<BlobRead, BlobError>> {
            Box::pin(async { Err(BlobError::NotFound) })
        }
        fn reference<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a crate::Principal,
            _: &'a BlobHash,
            _: &'a crate::GlobalId,
            _: Grant<'a>,
            _: Option<&'a str>,
        ) -> BoxFuture<'a, Result<(), BlobError>> {
            Box::pin(async { Err(BlobError::NotFound) })
        }
        fn release<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a crate::GlobalId,
            _: Option<&'a BlobHash>,
        ) -> BoxFuture<'a, Result<u64, BlobError>> {
            Box::pin(async { Ok(0) })
        }
    }

    fn blobs_ctx(manifest: &Manifest) -> ModuleCtx {
        ModuleCtxBuilder::new(manifest, serde_json::Value::Null, metrics(manifest.id))
            .service::<dyn Blobs>(Capability::Blobs, Arc::new(BoundBlobs(manifest.id)))
            .content(Arc::new(NoContent))
            .sealer(test_sealer())
            .household_modules(test_household_modules())
            .cursors(test_cursors())
            .build()
            .unwrap()
    }

    #[test]
    fn blobs_accessor_errors_without_declared_capability() {
        let ctx = blobs_ctx(&Manifest::new("notes", "0.1.0").contract("^1"));

        let error = ctx.blobs().map(|_| ()).unwrap_err();

        assert_eq!(
            error,
            CapabilityError::NotDeclared {
                module: "notes",
                capability: "blobs",
            }
        );
    }

    /// Answers every read with `not-found`.
    struct NoContent;

    impl Content for NoContent {
        fn read<'a>(
            &'a self,
            _: &'a TxScope,
            _: &'a crate::GlobalId,
            _: ByteRange,
        ) -> BoxFuture<'a, Result<crate::ContentRead, Problem>> {
            Box::pin(async { Err(Problem::core(CoreProblem::NotFound)) })
        }
        fn read_for<'a>(
            &'a self,
            _: &'a TxScope,
            _: &'a crate::GlobalId,
            _: &'a crate::GlobalId,
            _: ByteRange,
        ) -> BoxFuture<'a, Result<crate::ContentRead, Problem>> {
            Box::pin(async { Err(Problem::core(CoreProblem::NotFound)) })
        }
    }

    struct NoChanges;

    impl Changes for NoChanges {
        fn record<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a str,
            _: &'a [(crate::GlobalId, crate::ChangeKind)],
        ) -> BoxFuture<'a, Result<(), Problem>> {
            Box::pin(async { Ok(()) })
        }

        fn state<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a crate::Principal,
            _: &'a str,
        ) -> BoxFuture<'a, Result<crate::SyncState, Problem>> {
            Box::pin(async { Ok(crate::SyncState::new("s")) })
        }

        fn since<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a crate::Principal,
            _: &'a str,
            _: &'a crate::SyncState,
            _: u32,
            _: &'a dyn crate::ChangeFilter,
        ) -> BoxFuture<'a, Result<crate::ChangeSet, Problem>> {
            Box::pin(async { Err(Problem::core(CoreProblem::CannotCalculateChanges)) })
        }
    }

    struct NoTx;

    impl TxSource for NoTx {
        fn begin<'a>(&'a self, _: &'a TxScope) -> BoxFuture<'a, Result<HouseholdTx, Problem>> {
            Box::pin(async { Err(Problem::core(CoreProblem::NotReady)) })
        }
    }

    /// Accepts every submission and returns no hits.
    struct NoSearch;

    impl Search for NoSearch {
        fn index<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: crate::IndexDocument,
        ) -> BoxFuture<'a, Result<(), crate::SearchError>> {
            Box::pin(async { Ok(()) })
        }

        fn remove<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a crate::GlobalId,
            _: i64,
        ) -> BoxFuture<'a, Result<(), crate::SearchError>> {
            Box::pin(async { Ok(()) })
        }

        fn query<'a>(
            &'a self,
            _: &'a crate::Principal,
            _: crate::SearchQuery,
        ) -> BoxFuture<'a, Result<crate::SearchPage, Problem>> {
            Box::pin(async { Ok(crate::SearchPage::new(Vec::new(), None, Vec::new(), true)) })
        }
    }

    /// Accepts every activity and returns an empty feed.
    struct NoActivity;

    impl Activity for NoActivity {
        fn record<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: crate::NewActivity,
        ) -> BoxFuture<'a, Result<uuid::Uuid, crate::ActivityError>> {
            Box::pin(async { Ok(uuid::Uuid::now_v7()) })
        }

        fn feed<'a>(
            &'a self,
            _: &'a crate::Principal,
            _: crate::FeedQuery,
        ) -> BoxFuture<'a, Result<crate::FeedPage, Problem>> {
            Box::pin(async { Ok(crate::FeedPage::new(Vec::new(), None)) })
        }
    }

    #[test]
    fn activity_without_capability_is_capability_error() {
        let ctx = |manifest: &Manifest| {
            ModuleCtxBuilder::new(manifest, serde_json::Value::Null, metrics(manifest.id))
                .activity(Arc::new(NoActivity))
                .tx_source(Arc::new(NoTx))
                .sealer(test_sealer())
                .household_modules(test_household_modules())
                .cursors(test_cursors())
                .build()
                .unwrap()
        };

        let error = ctx(&Manifest::new("notes", "0.1.0").contract("^1"))
            .activity()
            .map(|_| ())
            .unwrap_err();
        assert_eq!(
            error,
            CapabilityError::NotDeclared {
                module: "notes",
                capability: "activity",
            }
        );
        let notes = Manifest::new("notes", "0.1.0")
            .contract("^1")
            .capabilities(&[Capability::Activity]);
        assert!(ctx(&notes).activity().is_ok());
    }

    #[test]
    fn search_without_capability_is_capability_error() {
        let ctx = |manifest: &Manifest| {
            ModuleCtxBuilder::new(manifest, serde_json::Value::Null, metrics(manifest.id))
                .search(Arc::new(NoSearch))
                .tx_source(Arc::new(NoTx))
                .sealer(test_sealer())
                .household_modules(test_household_modules())
                .cursors(test_cursors())
                .build()
                .unwrap()
        };

        let error = ctx(&Manifest::new("notes", "0.1.0").contract("^1"))
            .search()
            .map(|_| ())
            .unwrap_err();
        assert_eq!(
            error,
            CapabilityError::NotDeclared {
                module: "notes",
                capability: "search",
            }
        );
        let notes = Manifest::new("notes", "0.1.0")
            .contract("^1")
            .capabilities(&[Capability::Search]);
        assert!(ctx(&notes).search().is_ok());
    }

    #[test]
    fn changes_accessor_needs_db_capability() {
        let ctx = |manifest: &Manifest| {
            ModuleCtxBuilder::new(manifest, serde_json::Value::Null, metrics(manifest.id))
                .changes(Arc::new(NoChanges))
                .tx_source(Arc::new(NoTx))
                .sealer(test_sealer())
                .household_modules(test_household_modules())
                .cursors(test_cursors())
                .build()
                .unwrap()
        };

        let error = ctx(&Manifest::new("notes", "0.1.0").contract("^1"))
            .changes()
            .map(|_| ())
            .unwrap_err();
        assert_eq!(
            error,
            CapabilityError::NotDeclared {
                module: "notes",
                capability: "db",
            }
        );
        let files = Manifest::new("files", "0.1.0")
            .contract("^1")
            .capabilities(&[Capability::Db]);
        assert!(ctx(&files).changes().is_ok());
    }

    #[test]
    fn changes_are_bound_to_the_module() {
        let changes = ModuleChanges {
            module: "files",
            changes: Arc::new(NoChanges),
        };

        changes.own("files/folder:x").unwrap();
        changes.own("files/folders").unwrap();
        for foreign in ["photos/album:x", "filesx/folders", "files", ""] {
            let problem = changes.own(foreign).unwrap_err();
            assert_eq!(problem.status(), http::StatusCode::INTERNAL_SERVER_ERROR);
        }
    }

    #[test]
    fn content_accessor_errors_without_blobs_capability() {
        let ctx = blobs_ctx(&Manifest::new("notes", "0.1.0").contract("^1"));

        let error = ctx.content().map(|_| ()).unwrap_err();

        assert_eq!(
            error,
            CapabilityError::NotDeclared {
                module: "notes",
                capability: "blobs",
            }
        );
        let ctx = blobs_ctx(
            &Manifest::new("photos", "0.1.0")
                .contract("^1")
                .capabilities(&[Capability::Blobs]),
        );
        assert!(ctx.content().is_ok());
    }

    #[test]
    fn blobs_without_content_service_fails_build() {
        let manifest = Manifest::new("photos", "0.1.0")
            .contract("^1")
            .capabilities(&[Capability::Blobs]);

        let error = ModuleCtxBuilder::new(&manifest, serde_json::Value::Null, metrics("photos"))
            .service::<dyn Blobs>(Capability::Blobs, Arc::new(BoundBlobs("photos")))
            .sealer(test_sealer())
            .household_modules(test_household_modules())
            .cursors(test_cursors())
            .build()
            .unwrap_err();

        assert_eq!(
            error,
            MissingService {
                module: "photos",
                capability: "content",
            }
        );
    }

    #[tokio::test]
    async fn module_ctx_blobs_handle_is_bound_to_module_id() {
        let manifest = |id| {
            Manifest::new(id, "0.1.0")
                .contract("^1")
                .capabilities(&[Capability::Blobs])
        };
        let household = crate::HouseholdId::new();
        let scope = TxScope::for_job(household, "x");
        for id in ["files", "photos"] {
            let ctx = blobs_ctx(&manifest(id));
            let body: ByteStream = Box::pin(Empty);

            let (_, receipt) = ctx
                .blobs()
                .unwrap()
                .put(&scope, body, None, None)
                .await
                .unwrap();

            assert_eq!(receipt.module(), id);
            assert_eq!(receipt.household(), household);
        }
    }

    /// Accepts no operation; the accessor test never calls one.
    struct NoScratch;

    impl Scratch for NoScratch {
        fn dir(&self) -> &std::path::Path {
            std::path::Path::new("/nonexistent")
        }

        fn create<'a>(
            &'a self,
            _: &'a str,
        ) -> BoxFuture<'a, Result<crate::ScratchFile, crate::ScratchError>> {
            Box::pin(async { Err(crate::ScratchError::InvalidPath) })
        }

        fn remove<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<(), crate::ScratchError>> {
            Box::pin(async { Err(crate::ScratchError::InvalidPath) })
        }

        fn usage(&self) -> crate::ScratchUsage {
            crate::ScratchUsage::new(0, 0)
        }
    }

    #[test]
    fn scratch_without_capability_is_capability_error() {
        let ctx = |manifest: &Manifest| {
            ModuleCtxBuilder::new(manifest, serde_json::Value::Null, metrics(manifest.id))
                .service::<dyn Scratch>(Capability::Scratch, Arc::new(NoScratch))
                .sealer(test_sealer())
                .household_modules(test_household_modules())
                .cursors(test_cursors())
                .build()
                .unwrap()
        };

        let error = ctx(&Manifest::new("notes", "0.1.0").contract("^1"))
            .scratch()
            .map(|_| ())
            .unwrap_err();
        assert_eq!(
            error,
            CapabilityError::NotDeclared {
                module: "notes",
                capability: "scratch",
            }
        );
        let music = Manifest::new("music", "0.1.0")
            .contract("^1")
            .capabilities(&[Capability::Scratch]);
        assert!(ctx(&music).scratch().is_ok());
    }

    struct Empty;

    impl futures_core::Stream for Empty {
        type Item = Result<bytes::Bytes, std::io::Error>;
        fn poll_next(
            self: std::pin::Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
        ) -> std::task::Poll<Option<Self::Item>> {
            std::task::Poll::Ready(None)
        }
    }
}
