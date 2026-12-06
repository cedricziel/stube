//! The authorization performance gate (design D18): checks at folder depth 20 must
//! stay within p99 10 ms cold (no shared cache) and 0.5 ms warm. `make perf-authz`
//! runs the reference dataset; the stub test proves the gate catches a slow engine.

#![expect(
    clippy::unwrap_used,
    clippy::print_stdout,
    reason = "fixtures fail the test by panicking; the gate prints its measurements"
)]

#[path = "support/perf_seed.rs"]
mod perf_seed;

use std::sync::Arc;
use std::time::{Duration, Instant};

use perf_seed::{Household, Rng, Size};
use stube_authz::CompiledSchema;
use stube_authz::engine::Engine;
use stube_db::ModuleTxSource;
use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::testing::TestDb;
use stube_sdk::authz::{
    AuthzError, AuthzTypeDef, ObjectRef, SubjectRef, SubjectType as S, TupleKey, TupleWrite,
};
use stube_sdk::principal::{Jti, PrincipalKind, Role, Scopes};
use stube_sdk::{AccountId, BoxFuture, HouseholdTx, Principal, TxScope, TxSource};
use uuid::Uuid;

/// The p99 a cold check (no shared cache) may take at most.
const COLD_P99: Duration = Duration::from_millis(10);
/// The p99 a warm check may take at most.
const WARM_P99: Duration = Duration::from_micros(500);

/// The built-ins plus `perf/folder` as in design D2 and a `perf/tag` that no folder
/// permission reads (the concurrent write stream).
fn schema() -> CompiledSchema {
    let perf = [
        AuthzTypeDef::new("folder")
            .relation("parent", [S::type_("perf/folder")])
            .relation("owner", [S::ACCOUNT])
            .relation("editor", S::SHAREES)
            .relation("viewer", S::SHAREES_AND_LINK)
            .permission("edit", ["owner", "editor", "parent->edit"])
            .permission("view", ["viewer", "edit", "parent->view"])
            .permission("delete", ["owner", "parent->delete"])
            .permission("share", ["owner", "parent->share", "household:manage"])
            .visibility("view")
            .share_role("viewer", "view")
            .share_role("editor", "edit"),
        AuthzTypeDef::new("tag")
            .relation("holder", [S::ACCOUNT])
            .permission("view", ["holder"])
            .visibility("view"),
    ];
    let core = stube_authz::builtins::builtins();
    stube_authz::schema::compile(
        core.iter()
            .map(|d| (stube_sdk::CORE_ID, d))
            .chain(perf.iter().map(|d| ("perf", d))),
    )
    .unwrap()
}

fn member(household: &Household, account: Uuid) -> Principal {
    Principal::mint(PrincipalKind::User, Jti::new("perf"), Scopes::default())
        .with_account_id(AccountId::from_uuid(account).unwrap())
        .with_household_id(household.id)
        .with_membership_role(Role::Member)
}

/// What the gate measures: one check in a fresh transaction.
trait Checker: Sync {
    fn check<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        p: &'a Principal,
        object: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<bool, AuthzError>>;
}

impl Checker for Engine {
    fn check<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        p: &'a Principal,
        object: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<bool, AuthzError>> {
        Box::pin(Self::check(self, tx, p, "view", object))
    }
}

/// The real engine behind an artificial 20 ms delay.
struct Delayed(Engine);

impl Checker for Delayed {
    fn check<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        p: &'a Principal,
        object: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<bool, AuthzError>> {
        Box::pin(async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            self.0.check(tx, p, "view", object).await
        })
    }
}

struct Dataset {
    _db: TestDb,
    source: ModuleTxSource,
    households: Vec<Household>,
}

async fn dataset(size: Size) -> Dataset {
    let db = TestDb::new().await.unwrap();
    migrate(
        db.db(),
        &[
            stube_db::core_migrations(),
            stube_identity::migrations(),
            stube_authz::migrations(),
        ],
    )
    .await
    .unwrap();
    let mut ids = Vec::new();
    for i in 0..size.households {
        let created = Households::new(db.db().clone())
            .create(&format!("H{i}"))
            .await
            .unwrap();
        ids.push(created.id);
    }
    let started = Instant::now();
    let households = perf_seed::seed(db.db(), &ids, size).await;
    println!("seeded {size:?} in {:?}", started.elapsed());
    Dataset {
        source: ModuleTxSource::new(db.db().clone(), "core").unwrap(),
        _db: db,
        households,
    }
}

/// `count` positive and `count` negative checks of the deepest spine folder for random
/// accounts, each in a fresh transaction; the sorted durations of the checks alone.
async fn measure(data: &Dataset, checker: &dyn Checker, count: usize) -> Vec<Duration> {
    let mut rng = Rng::new(0x00C4_ECC5);
    let mut durations = Vec::with_capacity(2 * count);
    for i in 0..2 * count {
        let household = &data.households[rng.below(data.households.len())];
        let granted = i % 2 == 0;
        let accounts = if granted {
            &household.granted
        } else {
            &household.denied
        };
        let p = member(household, accounts[rng.below(accounts.len())]);
        let leaf = ObjectRef::new("perf/folder", household.leaf);
        let mut tx = data
            .source
            .begin(&TxScope::for_job(household.id, "perf"))
            .await
            .unwrap();
        let started = Instant::now();
        let result = checker.check(&mut tx, &p, &leaf).await.unwrap();
        durations.push(started.elapsed());
        tx.rollback().await.unwrap();
        assert_eq!(result, granted, "check {i} gave the wrong answer");
    }
    durations.sort_unstable();
    durations
}

fn p99(sorted: &[Duration]) -> Duration {
    sorted[(sorted.len() * 99).div_ceil(100) - 1]
}

/// Measures cold and warm p99 and fails above the targets.
async fn gate(
    data: &Dataset,
    cold: &dyn Checker,
    warm: &dyn Checker,
    count: usize,
) -> Result<(), String> {
    let cold_p99 = p99(&measure(data, cold, count).await);
    // The first pass fills the shared cache; the second is measured.
    measure(data, warm, count).await;
    let warm_p99 = p99(&measure(data, warm, count).await);
    println!("check p99 at depth 20: cold {cold_p99:?}, warm {warm_p99:?}");
    let mut failures = Vec::new();
    if cold_p99 > COLD_P99 {
        failures.push(format!("cold p99 {cold_p99:?} > {COLD_P99:?}"));
    }
    if warm_p99 > WARM_P99 {
        failures.push(format!("warm p99 {warm_p99:?} > {WARM_P99:?}"));
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; "))
    }
}

#[tokio::test]
async fn stub_engine_fails_the_gate() {
    let data = dataset(Size {
        households: 1,
        folders: 200,
    })
    .await;
    let schema = Arc::new(schema());
    let cold = Delayed(Engine::without_cache(Arc::clone(&schema)));
    let warm = Delayed(Engine::new(schema));

    let outcome = gate(&data, &cold, &warm, 20).await;

    let failure = outcome.expect_err("a 20 ms engine must fail the gate");
    assert!(
        failure.contains("cold p99") && failure.contains("warm p99"),
        "{failure}"
    );
}

/// Listing cursors for the printed `list_objects` measurement only.
struct PlainCursors;

impl stube_sdk::Cursors for PlainCursors {
    fn seal(
        &self,
        _: &Principal,
        _: &str,
        _: [u8; 32],
        keyset: &serde_json::Value,
    ) -> Result<String, stube_sdk::Problem> {
        Ok(keyset.to_string())
    }

    fn open(
        &self,
        _: &Principal,
        _: &str,
        _: [u8; 32],
        cursor: &str,
    ) -> Result<serde_json::Value, stube_sdk::Problem> {
        serde_json::from_str(cursor).map_err(|_| stube_sdk::Problem::validation([]))
    }
}

/// Prints, without gating: `list_objects` first-page latency, the same during a
/// concurrent write stream on another type, and single-write latency.
async fn report(data: &Dataset, engine: &Arc<Engine>) {
    let household = &data.households[0];
    let p = member(household, household.denied[0]);
    let scope = TxScope::for_job(household.id, "perf");
    let list = |engine: Arc<Engine>, p: Principal| {
        let source = &data.source;
        let scope = &scope;
        async move {
            let mut tx = source.begin(scope).await.unwrap();
            let started = Instant::now();
            engine
                .list_objects(&mut tx, &p, "view", "perf/folder", None, 100)
                .await
                .unwrap();
            let elapsed = started.elapsed();
            tx.rollback().await.unwrap();
            elapsed
        }
    };
    println!(
        "list_objects first page, cold: {:?}",
        list(Arc::clone(engine), p.clone()).await
    );
    println!(
        "list_objects first page, cached set: {:?}",
        list(Arc::clone(engine), p.clone()).await
    );

    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let writer = {
        let (engine, stop, source, scope) = (
            Arc::clone(engine),
            Arc::clone(&stop),
            data.source.clone(),
            scope.clone(),
        );
        let actor = p.clone();
        tokio::spawn(async move {
            let mut writes = 0_u32;
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                let mut tx = source.begin(&scope).await.unwrap();
                let key = TupleKey::new(
                    ObjectRef::new("perf/tag", Uuid::now_v7()),
                    "holder",
                    SubjectRef::new("core/account", Uuid::now_v7()),
                );
                engine
                    .write(&mut tx, &actor, &[TupleWrite::permanent(key)], &[])
                    .await
                    .unwrap();
                tx.commit().await.unwrap();
                writes += 1;
            }
            writes
        })
    };
    let during = list(Arc::clone(engine), p.clone()).await;
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let written = writer.await.unwrap();
    println!("list_objects first page during {written} tag writes: {during:?}");

    let mut tx = data.source.begin(&scope).await.unwrap();
    let key = TupleKey::new(
        ObjectRef::new("perf/folder", household.leaf),
        "viewer",
        SubjectRef::new("core/account", household.denied[0]),
    );
    let started = Instant::now();
    engine
        .write(&mut tx, &p, &[TupleWrite::permanent(key)], &[])
        .await
        .unwrap();
    println!("single write: {:?}", started.elapsed());
    tx.rollback().await.unwrap();
}

#[tokio::test]
#[ignore = "seeds about 1.1 M tuples; run with `make perf-authz`"]
async fn check_p99_depth_20() {
    let data = dataset(Size::REFERENCE).await;
    let schema = Arc::new(schema());
    let cold = Engine::without_cache(Arc::clone(&schema));
    let warm = Arc::new(Engine::new(schema).with_cursors(Arc::new(PlainCursors)));

    let outcome = gate(&data, &cold, warm.as_ref(), 1000).await;
    report(&data, &warm).await;

    outcome.unwrap();
}
