//! The dates one module offers and another reads (change `calendar-birthdays`): the source
//! runs in its own module's context with the scope of the caller, and checks access itself.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::{Arc, RwLock};

use stube_sdk::contributions::AllContributions;
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::time::Date;
use stube_sdk::{
    Actor, BoxFuture, CoreProblem, DateSource, DatedObjects, Dates, ModuleCtx, Problem, TxScope,
};

/// The service behind `ctx.dates()`, the same for every reader.
#[derive(Clone)]
pub(crate) struct DatesService(Arc<Shared>);

struct Shared {
    contributions: Arc<AllContributions>,
    household_modules: Arc<dyn HouseholdModules>,
    /// The contexts of the modules that offer dates, by module id. Each holds a handle on this
    /// service; the cycle lives as long as the server.
    contexts: RwLock<BTreeMap<&'static str, ModuleCtx>>,
}

impl DatesService {
    /// The service over the sources in `contributions`.
    pub(crate) fn new(
        contributions: Arc<AllContributions>,
        household_modules: Arc<dyn HouseholdModules>,
    ) -> Self {
        Self(Arc::new(Shared {
            contributions,
            household_modules,
            contexts: RwLock::default(),
        }))
    }

    /// Makes `ctx` the context in which its module's sources run.
    pub(crate) fn register(&self, ctx: &ModuleCtx) {
        let module = ctx.module_id();
        if self.sources().any(|(owner, _)| owner == module) {
            self.0
                .contexts
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(module, ctx.clone());
        }
    }

    fn sources(&self) -> impl Iterator<Item = (&'static str, &dyn DateSource)> {
        self.0
            .contributions
            .get::<Box<dyn DateSource>>()
            .map(|(owner, source)| (owner, source.as_ref()))
    }

    async fn checked(
        &self,
        scope: &TxScope,
        kind: &str,
        range: Range<Date>,
        limit: usize,
    ) -> Result<Option<DatedObjects>, Problem> {
        if !matches!(scope.actor(), Actor::Principal(_)) {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        let Some((owner, source)) = self.sources().find(|(_, source)| source.kind() == kind) else {
            return Ok(None);
        };
        let modules = &self.0.household_modules;
        if !modules.is_enabled(scope.household(), owner).await? {
            return Ok(None);
        }
        let ctx = self
            .0
            .contexts
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(owner)
            .cloned()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))?;
        let found = source
            .dates(&ctx, scope, range.clone(), limit)
            .await
            .map_err(|problem| {
                // Its texts can name an object of the caller.
                tracing::error!(kind, problem = problem.type_uri(), "date source failed");
                Problem::core(CoreProblem::Internal)
            })?;
        Ok(found.map(|found| within(found, owner, &range, limit)))
    }
}

/// `found` without what `owner` must not offer or was not asked for.
fn within(mut found: DatedObjects, owner: &str, range: &Range<Date>, limit: usize) -> DatedObjects {
    found
        .items
        .retain(|item| item.object.module() == owner && range.contains(&item.date));
    if found.items.len() > limit {
        found.items.truncate(limit);
        found.incomplete = true;
    }
    found
}

impl Dates for DatesService {
    fn read<'a>(
        &'a self,
        scope: &'a TxScope,
        kind: &'a str,
        range: Range<Date>,
        limit: usize,
    ) -> BoxFuture<'a, Result<Option<DatedObjects>, Problem>> {
        Box::pin(self.checked(scope, kind, range, limit))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Mutex;

    use stube_sdk::contributions::{self, Validators};
    use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics};
    use stube_sdk::time::macros::date;
    use stube_sdk::{
        AccountId, Capability, Contributions, DatedObject, GlobalId, HouseholdId, Jti, Manifest,
        Module, ModuleError, ModulesConfig, Principal, PrincipalKind, Registry, Role, Scopes,
        SharedMetrics,
    };

    use super::*;

    const KIND: &str = "people/birthday";

    /// What the source saw: the module whose context it got, and the caller.
    type Seen = Arc<Mutex<Vec<(&'static str, Option<AccountId>)>>>;

    /// Answers what it is given, and only to callers who may read `people`.
    struct Birthdays {
        seen: Seen,
        answer: Result<DatedObjects, CoreProblem>,
    }

    impl DateSource for Birthdays {
        fn kind(&self) -> &'static str {
            KIND
        }

        fn dates<'a>(
            &'a self,
            ctx: &'a ModuleCtx,
            scope: &'a TxScope,
            _: Range<Date>,
            _: usize,
        ) -> BoxFuture<'a, Result<Option<DatedObjects>, Problem>> {
            Box::pin(async move {
                let Actor::Principal(caller) = scope.actor() else {
                    return Err(Problem::core(CoreProblem::Internal));
                };
                self.seen
                    .lock()
                    .unwrap()
                    .push((ctx.module_id(), caller.account_id()));
                if !caller.scopes().has("people:read") {
                    return Ok(None);
                }
                self.answer.clone().map(Some).map_err(Problem::core)
            })
        }
    }

    /// Offers the dates.
    struct People(Mutex<Option<Birthdays>>);

    impl Module for People {
        fn manifest(&self) -> Manifest {
            Manifest::new("people", "0.1.0").contract("^1.51")
        }

        fn contribute(&self, all: &mut Contributions) -> Result<(), ModuleError> {
            let source = self.0.lock().unwrap().take().unwrap();
            all.add::<Box<dyn DateSource>>(Box::new(source));
            Ok(())
        }
    }

    /// Reads them.
    struct Planner;

    impl Module for Planner {
        fn manifest(&self) -> Manifest {
            Manifest::new("planner", "0.1.0")
                .contract("^1.51")
                .capabilities(&[Capability::Dates])
        }
    }

    /// The modules that are on in each household.
    struct On(BTreeSet<(HouseholdId, &'static str)>);

    impl HouseholdModules for On {
        fn is_enabled<'a>(
            &'a self,
            household: HouseholdId,
            module: &'a str,
        ) -> BoxFuture<'a, Result<bool, Problem>> {
            let on = self
                .0
                .iter()
                .any(|(h, id)| *h == household && *id == module);
            Box::pin(async move { Ok(on) })
        }

        fn enabled_set(&self, _: HouseholdId) -> BoxFuture<'_, Result<BTreeSet<String>, Problem>> {
            Box::pin(async { Ok(BTreeSet::new()) })
        }
    }

    struct Setup {
        planner: ModuleCtx,
        household: HouseholdId,
        seen: Seen,
    }

    impl Setup {
        /// Both modules, with a source that answers `answer`.
        fn new(answer: Result<DatedObjects, CoreProblem>) -> Self {
            let seen = Seen::default();
            let source = Birthdays {
                seen: Arc::clone(&seen),
                answer,
            };
            let mut registry = Registry::default();
            registry.provide(Capability::Dates);
            registry
                .register(Box::new(People(Mutex::new(Some(source)))))
                .unwrap();
            registry.register(Box::new(Planner)).unwrap();
            let order = registry.resolve(&ModulesConfig::default()).unwrap();
            let all = contributions::collect(&order, &Validators::new())
                .unwrap()
                .contributions;
            let household = HouseholdId::new();
            let on: Arc<dyn HouseholdModules> =
                Arc::new(On([(household, "people"), (household, "planner")].into()));
            let service = DatesService::new(Arc::new(all), Arc::clone(&on));
            let context = |module: &dyn Module| {
                let manifest = module.manifest();
                let ctx = ModuleCtxBuilder::new(
                    &manifest,
                    serde_json::Value::Null,
                    ModuleMetrics::new(manifest.id, Arc::new(SharedMetrics::default())),
                )
                .sealer(Arc::new(crate::ctx::tests::NoSealer))
                .household_modules(Arc::clone(&on))
                .cursors(crate::ctx::tests::cursors())
                .service::<dyn Dates>(Capability::Dates, Arc::new(service.clone()))
                .build()
                .unwrap();
                service.register(&ctx);
                ctx
            };
            context(&People(Mutex::default()));
            Self {
                planner: context(&Planner),
                household,
                seen,
            }
        }

        async fn read(
            &self,
            scope: &TxScope,
            kind: &str,
            limit: usize,
        ) -> Result<Option<DatedObjects>, Problem> {
            let march = date!(2027 - 03 - 01)..date!(2027 - 04 - 01);
            self.planner
                .dates()
                .unwrap()
                .read(scope, kind, march, limit)
                .await
        }
    }

    fn caller(household: HouseholdId, scopes: &str) -> (AccountId, TxScope) {
        let account = AccountId::new();
        let caller = Principal::mint(
            PrincipalKind::User,
            Jti::new("test"),
            scopes.split(' ').collect::<Scopes>(),
        )
        .with_account_id(account)
        .with_household_id(household)
        .with_membership_role(Role::Member);
        (account, TxScope::from_principal(&caller).unwrap())
    }

    fn on(module: &str, day: Date) -> DatedObject {
        let id = GlobalId::from_parts(module, "card", uuid::Uuid::now_v7()).unwrap();
        DatedObject::new(id, "1".to_owned(), "Robin".to_owned(), day)
    }

    #[tokio::test]
    async fn date_source_runs_as_the_caller() {
        let robin = on("people", date!(2027 - 03 - 12)).with_since(date!(1987 - 03 - 12));
        let answer = DatedObjects::new(vec![robin], true);
        let setup = Setup::new(Ok(answer.clone()));
        let (reader, scope) = caller(setup.household, "planner:read people:read");
        let (other, without) = caller(setup.household, "planner:read");

        assert_eq!(setup.read(&scope, KIND, 10).await.unwrap(), Some(answer));
        assert_eq!(setup.read(&without, KIND, 10).await.unwrap(), None);

        assert_eq!(
            *setup.seen.lock().unwrap(),
            [("people", Some(reader)), ("people", Some(other))]
        );
    }

    #[tokio::test]
    async fn module_that_is_off_offers_no_dates() {
        let setup = Setup::new(Ok(DatedObjects::default()));
        let (_, here) = caller(setup.household, "people:read");
        let (_, elsewhere) = caller(HouseholdId::new(), "people:read");

        assert!(setup.read(&here, KIND, 10).await.unwrap().is_some());
        assert_eq!(setup.read(&elsewhere, KIND, 10).await.unwrap(), None);
        assert_eq!(setup.read(&here, "people/x", 10).await.unwrap(), None);
        assert_eq!(setup.seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn job_reads_no_dates() {
        let setup = Setup::new(Ok(DatedObjects::default()));
        let job = TxScope::for_job(setup.household, "planner.tidy");

        let refused = setup.read(&job, KIND, 10).await.unwrap_err();

        assert_eq!(refused.type_uri(), CoreProblem::Forbidden.type_uri());
        assert!(setup.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn foreign_objects_and_days_are_dropped() {
        let first = on("people", date!(2027 - 03 - 01));
        let last = on("people", date!(2027 - 03 - 31));
        let setup = Setup::new(Ok(DatedObjects::new(
            vec![
                on("people", date!(2027 - 02 - 28)),
                first.clone(),
                on("planner", date!(2027 - 03 - 02)),
                last.clone(),
                on("people", date!(2027 - 04 - 01)),
            ],
            false,
        )));
        let (_, scope) = caller(setup.household, "people:read");

        let both = setup.read(&scope, KIND, 2).await.unwrap().unwrap();
        assert_eq!(both, DatedObjects::new(vec![first.clone(), last], false));

        let one = setup.read(&scope, KIND, 1).await.unwrap().unwrap();
        assert_eq!(one, DatedObjects::new(vec![first], true));
    }

    #[tokio::test]
    async fn failing_source_says_nothing_about_its_objects() {
        let setup = Setup::new(Err(CoreProblem::NotFound));
        let (_, scope) = caller(setup.household, "people:read");

        let failed = setup.read(&scope, KIND, 10).await.unwrap_err();

        assert_eq!(failed.type_uri(), CoreProblem::Internal.type_uri());
    }
}
