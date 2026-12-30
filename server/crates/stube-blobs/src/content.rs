//! The object content service (files design D15): reads another module's object by
//! global ID after the core authorized the read, through the [`ContentSource`] the
//! owning module contributed.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, RwLock};

use prometheus_client::encoding::EncodeLabelSet;
use prometheus_client::metrics::counter::Counter;
use prometheus_client::metrics::family::Family;
use stube_db::{Db, ModuleTxSource};
use stube_sdk::authz::{Authz, ObjectRef};
use stube_sdk::blobs::{ByteRange, RANGE_NOT_SATISFIABLE};
use stube_sdk::content::{
    Content, ContentGrant, ContentRead, ContentReader, ContentSource, Presence,
};
use stube_sdk::contributions::AllContributions;
use stube_sdk::events::{EventSubscriber, EventType, SubscriberScope};
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::problem::{CoreProblem, Problem};
use stube_sdk::scope::{Actor, TxScope, TxSource};
use stube_sdk::{BoxFuture, GlobalId, Manifest, ModuleCtx, SharedMetrics, TypePattern};

/// The source problem types a read passes on; every other source error is `internal`.
const PASSED_ON: [&str; 3] = [
    CoreProblem::NotFound.type_uri(),
    RANGE_NOT_SATISFIABLE,
    "urn:stube:problem:files:mount-unavailable",
];

/// The job kind of the scope a source opens content in.
const SOURCE_JOB: &str = "core.content";

/// `stube_content_read_for_total{module}`: reads on behalf of a related object.
const READ_FOR_METRIC: &str = "stube_content_read_for";

/// The label set of [`READ_FOR_METRIC`].
#[derive(Clone, Debug, Hash, PartialEq, Eq, EncodeLabelSet)]
struct ReadForLabels {
    module: String,
}

/// The content service of every enabled module. [`ContentService::bind`] hands each
/// module its own handle; [`ContentService::register`] adds each module's context once
/// it is built, so sources run in their own module's context.
#[derive(Clone)]
pub struct ContentService(Arc<Shared>);

struct Shared {
    contributions: Arc<AllContributions>,
    /// The object types each module may read, from its `Manifest.content_reads`; its own
    /// types need no entry.
    reads: BTreeMap<&'static str, BTreeSet<&'static str>>,
    /// The object types each reader module declares a household subscriber for (for one
    /// of the type's events).
    subscribed: BTreeMap<&'static str, BTreeSet<String>>,
    household_modules: Arc<dyn HouseholdModules>,
    authz: Arc<dyn Authz>,
    /// The transactions the principal check runs in.
    tx: ModuleTxSource,
    /// Reads on behalf of a related object, by module.
    read_for: Family<ReadForLabels, Counter>,
    /// The started modules' contexts, by module id. Each context holds a handle on this
    /// service; the cycle lives as long as the server.
    contexts: RwLock<BTreeMap<&'static str, ModuleCtx>>,
}

impl ContentService {
    /// The service over the sources and subscribers in `contributions`; `manifests`
    /// carry each module's content declarations, and principal checks run in
    /// transactions of `db`. The read-for counter is registered on `metrics`.
    #[must_use]
    pub fn new(
        contributions: Arc<AllContributions>,
        manifests: &[Manifest],
        household_modules: Arc<dyn HouseholdModules>,
        authz: Arc<dyn Authz>,
        db: Db,
        metrics: &SharedMetrics,
    ) -> Self {
        let subscribed = subscribed(&contributions);
        let reads = manifests
            .iter()
            .map(|manifest| {
                (
                    manifest.id,
                    manifest.content_reads.iter().copied().collect(),
                )
            })
            .collect();
        let read_for = Family::default();
        metrics.register(
            stube_sdk::CORE_ID,
            READ_FOR_METRIC,
            "Content reads through a related object, by module",
            read_for.clone(),
        );
        let tx = ModuleTxSource::new(db, stube_sdk::CORE_ID)
            .unwrap_or_else(|_| unreachable!("`m_core` is a valid schema name"));
        Self(Arc::new(Shared {
            contributions,
            reads,
            subscribed,
            household_modules,
            authz,
            tx,
            read_for,
            contexts: RwLock::new(BTreeMap::new()),
        }))
    }

    /// The handle of module `module`.
    #[must_use]
    pub fn bind(&self, module: &'static str) -> Arc<dyn Content> {
        Arc::new(Bound {
            shared: Arc::clone(&self.0),
            module,
        })
    }

    /// Makes `ctx` the context its module's sources open content in; contexts of modules
    /// without a source are not kept.
    pub fn register(&self, ctx: &ModuleCtx) {
        let module = ctx.module_id();
        if self
            .0
            .contributions
            .get::<Box<dyn ContentSource>>()
            .any(|(owner, _)| owner == module)
        {
            self.0
                .contexts
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(module, ctx.clone());
        }
    }
}

impl std::fmt::Debug for ContentService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ContentService").finish_non_exhaustive()
    }
}

/// [`Shared::subscribed`]: a household subscriber of a module matches an event type
/// `dev.stube.<owner>.<type>.<verb>` some module declares.
fn subscribed(all: &AllContributions) -> BTreeMap<&'static str, BTreeSet<String>> {
    let mut types: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
    for (module, subscriber) in all.get::<EventSubscriber>() {
        if subscriber.scope != SubscriberScope::Household {
            continue;
        }
        let patterns: Vec<_> = subscriber
            .patterns
            .iter()
            .filter_map(|p| TypePattern::parse(p).ok())
            .collect();
        for (_, event) in all.get::<EventType>() {
            if patterns.iter().any(|p| p.matches(&event.type_))
                && let Some(object_type) = object_type_of(&event.type_)
            {
                types.entry(module).or_default().insert(object_type);
            }
        }
    }
    types
}

/// `files/file` for `dev.stube.files.file.created`.
fn object_type_of(event_type: &str) -> Option<String> {
    let mut parts = event_type.strip_prefix("dev.stube.")?.split('.');
    let (module, ty, _verb) = (parts.next()?, parts.next()?, parts.next()?);
    Some(format!("{module}/{ty}"))
}

/// One module's [`Content`] handle.
struct Bound {
    shared: Arc<Shared>,
    module: &'static str,
}

impl Bound {
    /// The source of `object_type`, if some module serves it.
    fn source(&self, object_type: &str) -> Option<&dyn ContentSource> {
        self.shared
            .contributions
            .get::<Box<dyn ContentSource>>()
            .find(|(_, source)| source.object_type() == object_type)
            .map(|(_, source)| source.as_ref())
    }

    /// Whether this module may read `object_type`: its own types always, any other only
    /// when its manifest lists it.
    fn may_read(&self, object_type: &str) -> bool {
        is_owner(self.module, object_type)
            || self
                .shared
                .reads
                .get(self.module)
                .is_some_and(|types| types.contains(object_type))
    }

    /// Whether this module subscribes to the events of `object_type`.
    fn follows(&self, object_type: &str) -> bool {
        self.shared
            .subscribed
            .get(self.module)
            .is_some_and(|types| types.contains(object_type))
    }

    /// The context of module `owner`, once it started.
    fn context(&self, owner: &str) -> Result<ModuleCtx, Problem> {
        self.shared
            .contexts
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(owner)
            .cloned()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))
    }

    /// The source and owner of `object` after the checks every read makes: a known type
    /// served by an enabled module, and a declared one.
    async fn readable<'a>(
        &'a self,
        scope: &'a TxScope,
        object: &'a GlobalId,
    ) -> Result<(&'a dyn ContentSource, &'a str, String), Problem> {
        let not_found = || Problem::core(CoreProblem::NotFound);
        let object_ref = ObjectRef::from(object);
        let object_type = object_ref.type_name.as_str();
        let source = self.source(object_type).ok_or_else(not_found)?;
        let owner = object.module();
        if !self
            .shared
            .household_modules
            .is_enabled(scope.household(), owner)
            .await?
        {
            return Err(not_found());
        }
        if !self.may_read(object_type) {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        Ok((source, owner, object_type.to_owned()))
    }

    /// Opens the source of `owner` in its own module's context and checks the range it
    /// answered.
    async fn open(
        &self,
        scope: &TxScope,
        owner: &str,
        source: &dyn ContentSource,
        object: &GlobalId,
        range: ByteRange,
    ) -> Result<ContentRead, Problem> {
        let ctx = self.context(owner)?;
        let source_scope = TxScope::for_job(scope.household(), SOURCE_JOB);
        let reader = ContentReader::of(scope.actor());
        let read = source
            .open_for(&ctx, &source_scope, object, range, reader)
            .await
            .map_err(|problem| passed_on(problem, source.object_type()))?;
        check_range(read, range, source.object_type())
    }

    async fn read_checked(
        &self,
        scope: &TxScope,
        object: &GlobalId,
        range: ByteRange,
    ) -> Result<ContentRead, Problem> {
        let not_found = || Problem::core(CoreProblem::NotFound);
        let object_ref = ObjectRef::from(object);
        let (source, owner, object_type) = self.readable(scope, object).await?;
        match scope.actor() {
            Actor::Principal(principal) => {
                let mut tx = self.shared.tx.begin(scope).await?;
                let allowed = self
                    .shared
                    .authz
                    .check(&mut tx, principal, "view", &object_ref)
                    .await?;
                tx.rollback().await?;
                if !allowed {
                    return Err(not_found());
                }
            }
            _ if self.follows(&object_type) => {}
            _ => return Err(Problem::core(CoreProblem::Forbidden)),
        }
        let mut read = self.open(scope, owner, source, object, range).await?;
        // Whatever the source set, only the host's own grant is handed on.
        read.grant = read
            .meta
            .hash
            .map(|hash| ContentGrant::mint(scope.household(), self.module, object.clone(), hash));
        Ok(read)
    }

    async fn presence_checked(
        &self,
        scope: &TxScope,
        objects: &[GlobalId],
    ) -> Result<Vec<Presence>, Problem> {
        let Some(first) = objects.first() else {
            return Ok(Vec::new());
        };
        if matches!(scope.actor(), Actor::Principal(_)) {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        let of_one_type =
            |id: &GlobalId| (id.module(), id.type_name()) == (first.module(), first.type_name());
        if !objects.iter().all(of_one_type) {
            tracing::error!(module = self.module, "presence asked for several types");
            return Err(Problem::core(CoreProblem::Internal));
        }
        let (source, owner, object_type) = match self.readable(scope, first).await {
            Ok(found) => found,
            Err(problem) if problem.type_uri() == CoreProblem::NotFound.type_uri() => {
                return Ok(vec![Presence::Unknown; objects.len()]);
            }
            Err(problem) => return Err(problem),
        };
        if !self.follows(&object_type) {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        let ctx = self.context(owner)?;
        let source_scope = TxScope::for_job(scope.household(), SOURCE_JOB);
        let answers = source
            .presence(&ctx, &source_scope, objects)
            .await
            .map_err(|problem| passed_on(problem, &object_type))?;
        if answers.len() != objects.len() {
            tracing::error!(object_type, "content source answered for other objects");
            return Err(Problem::core(CoreProblem::Internal));
        }
        Ok(answers)
    }

    async fn read_for_checked(
        &self,
        scope: &TxScope,
        object: &GlobalId,
        via: &GlobalId,
        range: ByteRange,
    ) -> Result<ContentRead, Problem> {
        let not_found = || Problem::core(CoreProblem::NotFound);
        let Actor::Principal(principal) = scope.actor() else {
            return Err(Problem::core(CoreProblem::Forbidden));
        };
        let via_ref = ObjectRef::from(via);
        if !is_owner(self.module, &via_ref.type_name) {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        let object_ref = ObjectRef::from(object);
        let (source, owner, _object_type) = self.readable(scope, object).await?;
        let mut tx = self.shared.tx.begin(scope).await?;
        let view = self
            .shared
            .authz
            .check(&mut tx, principal, "view", &via_ref)
            .await?;
        let related = view
            && self
                .shared
                .authz
                .has_direct_subject(&mut tx, &via_ref, &object_ref)
                .await?;
        tx.rollback().await?;
        if !related {
            return Err(not_found());
        }
        tracing::info!(
            module = self.module,
            %via,
            %object,
            "content read through a related object"
        );
        self.shared
            .read_for
            .get_or_create(&ReadForLabels {
                module: self.module.to_owned(),
            })
            .inc();
        self.open(scope, owner, source, object, range).await
    }
}

/// Whether `module` owns `object_type` (`<module>/<type>`).
fn is_owner(module: &str, object_type: &str) -> bool {
    object_type
        .split_once('/')
        .is_some_and(|(owner, _)| owner == module)
}

impl Content for Bound {
    fn read<'a>(
        &'a self,
        scope: &'a TxScope,
        object: &'a GlobalId,
        range: ByteRange,
    ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
        Box::pin(self.read_checked(scope, object, range))
    }

    fn read_for<'a>(
        &'a self,
        scope: &'a TxScope,
        object: &'a GlobalId,
        via: &'a GlobalId,
        range: ByteRange,
    ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
        Box::pin(self.read_for_checked(scope, object, via, range))
    }

    fn presence<'a>(
        &'a self,
        scope: &'a TxScope,
        objects: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<Presence>, Problem>> {
        Box::pin(self.presence_checked(scope, objects))
    }
}

/// `problem` when readers may see it, else `internal`.
fn passed_on(problem: Problem, object_type: &str) -> Problem {
    if PASSED_ON.contains(&problem.type_uri()) {
        problem
    } else {
        tracing::error!(object_type, problem = problem.type_uri(), detail = ?problem.detail(), "content source failed");
        Problem::core(CoreProblem::Internal)
    }
}

/// `read` when it holds the bytes `range` selects, else `internal`: a source that
/// answers another range is broken.
fn check_range(
    read: ContentRead,
    range: ByteRange,
    object_type: &str,
) -> Result<ContentRead, Problem> {
    if range.resolve(read.meta.size) == Some(read.range.clone()) {
        Ok(read)
    } else {
        tracing::error!(object_type, ?range, returned = ?read.range, size = read.meta.size, "content source returned another range");
        Err(Problem::core(CoreProblem::Internal))
    }
}
