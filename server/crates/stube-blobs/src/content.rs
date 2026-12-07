//! The object content service (files design D15): reads another module's object by
//! global ID after the core authorized the read, through the [`ContentSource`] the
//! owning module contributed.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, RwLock};

use stube_db::{Db, ModuleTxSource};
use stube_sdk::authz::{Authz, ObjectRef};
use stube_sdk::blobs::{ByteRange, RANGE_NOT_SATISFIABLE};
use stube_sdk::content::{Content, ContentRead, ContentSource};
use stube_sdk::contributions::AllContributions;
use stube_sdk::events::{EventSubscriber, EventType, SubscriberScope};
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::problem::{CoreProblem, Problem};
use stube_sdk::scope::{Actor, TxScope, TxSource};
use stube_sdk::{BoxFuture, GlobalId, ModuleCtx, TypePattern};

/// The source problem types a read passes on; every other source error is `internal`.
const PASSED_ON: [&str; 3] = [
    CoreProblem::NotFound.type_uri(),
    RANGE_NOT_SATISFIABLE,
    "urn:stube:problem:files:mount-unavailable",
];

/// The job kind of the scope a source opens content in.
const SOURCE_JOB: &str = "core.content";

/// The content service of every enabled module. [`ContentService::bind`] hands each
/// module its own handle; [`ContentService::register`] adds each module's context once
/// it is built, so sources run in their own module's context.
#[derive(Clone)]
pub struct ContentService(Arc<Shared>);

struct Shared {
    contributions: Arc<AllContributions>,
    /// The object types each reader module declares a household subscriber for (for one
    /// of the type's events).
    subscribed: BTreeMap<&'static str, BTreeSet<String>>,
    household_modules: Arc<dyn HouseholdModules>,
    authz: Arc<dyn Authz>,
    /// The transactions the principal check runs in.
    tx: ModuleTxSource,
    /// The started modules' contexts, by module id. Each context holds a handle on this
    /// service; the cycle lives as long as the server.
    contexts: RwLock<BTreeMap<&'static str, ModuleCtx>>,
}

impl ContentService {
    /// The service over the sources and subscribers in `contributions`; principal checks
    /// run in transactions of `db`.
    #[must_use]
    pub fn new(
        contributions: Arc<AllContributions>,
        household_modules: Arc<dyn HouseholdModules>,
        authz: Arc<dyn Authz>,
        db: Db,
    ) -> Self {
        let subscribed = subscribed(&contributions);
        let tx = ModuleTxSource::new(db, stube_sdk::CORE_ID)
            .unwrap_or_else(|_| unreachable!("`m_core` is a valid schema name"));
        Self(Arc::new(Shared {
            contributions,
            subscribed,
            household_modules,
            authz,
            tx,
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
    async fn read_checked(
        &self,
        scope: &TxScope,
        object: &GlobalId,
        range: ByteRange,
    ) -> Result<ContentRead, Problem> {
        let not_found = || Problem::core(CoreProblem::NotFound);
        let object_ref = ObjectRef::from(object);
        let object_type = object_ref.type_name.as_str();
        let source = self
            .shared
            .contributions
            .get::<Box<dyn ContentSource>>()
            .find(|(_, source)| source.object_type() == object_type)
            .map(|(_, source)| source)
            .ok_or_else(not_found)?;
        let owner = object.module();
        if !self
            .shared
            .household_modules
            .is_enabled(scope.household(), owner)
            .await?
        {
            return Err(not_found());
        }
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
            _ if self
                .shared
                .subscribed
                .get(self.module)
                .is_some_and(|types| types.contains(object_type)) => {}
            _ => return Err(Problem::core(CoreProblem::Forbidden)),
        }
        let ctx = self
            .shared
            .contexts
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(owner)
            .cloned()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))?;
        let source_scope = TxScope::for_job(scope.household(), SOURCE_JOB);
        let read = source
            .open(&ctx, &source_scope, object, range)
            .await
            .map_err(|problem| passed_on(problem, object_type))?;
        check_range(read, range, object_type)
    }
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
        _: &'a GlobalId,
        _: &'a GlobalId,
        _: ByteRange,
    ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
        // Files group 33 adds reads on behalf of a related object; until then no
        // relation is found.
        let problem = match scope.actor() {
            Actor::Principal(_) => CoreProblem::NotFound,
            _ => CoreProblem::Forbidden,
        };
        Box::pin(async move { Err(Problem::core(problem)) })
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
