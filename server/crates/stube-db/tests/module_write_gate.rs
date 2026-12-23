//! A module write of a request commits only while the household has not turned the
//! module off (core-foundation D14).

#![expect(clippy::unwrap_used, clippy::panic, reason = "tests fail by panicking")]

use std::time::{Duration, Instant};

use stube_db::ModuleTxSource;
use stube_db::household_modules::{HouseholdModulesStore, ModuleAvailability};
use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::testing::TestDb;
use stube_sdk::db::sqlx;
use stube_sdk::scope::module_lock_name;
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource};
use stube_sdk::{
    AccountId, CoreProblem, HouseholdId, Jti, Principal, PrincipalKind, Problem, Scopes,
};

struct Fixture {
    db: TestDb,
    household: HouseholdId,
    store: HouseholdModulesStore,
}

impl Fixture {
    async fn new() -> Self {
        let db = TestDb::with_max_connections(8).await.unwrap();
        migrate(db.db(), &[stube_db::core_migrations()])
            .await
            .unwrap();
        let household = Households::new(db.db().clone())
            .create("A")
            .await
            .unwrap()
            .id;
        let store = HouseholdModulesStore::new(
            db.db().clone(),
            [ModuleAvailability {
                id: "notes".to_owned(),
                default_enabled: true,
                instance_enabled: true,
            }],
        );
        let mut tx = db.db().instance_tx().await.unwrap();
        sqlx::query("CREATE TABLE core.probe (household_id uuid)")
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        Self {
            db,
            household,
            store,
        }
    }

    fn request(&self) -> TxScope {
        let principal = Principal::mint(PrincipalKind::User, Jti::new("gate"), Scopes::default())
            .with_account_id(AccountId::new())
            .with_household_id(self.household);
        TxScope::from_principal(&principal).unwrap()
    }

    async fn begin(&self, scope: &TxScope) -> HouseholdTx {
        ModuleTxSource::new(self.db.db().clone(), "notes")
            .unwrap()
            .begin(scope)
            .await
            .unwrap()
    }

    /// A request's transaction that has written a row and not committed yet.
    async fn writer(&self) -> HouseholdTx {
        let mut tx = self.begin(&self.request()).await;
        write(&mut tx).await;
        tx
    }

    async fn core_tx(&self) -> HouseholdTx {
        ModuleTxSource::core(self.db.db().clone())
            .begin(&TxScope::for_job(self.household, "test"))
            .await
            .unwrap()
    }

    async fn choose(&self, enabled: bool) {
        let mut tx = self.core_tx().await;
        self.store
            .set(&mut tx, "notes", enabled, None)
            .await
            .unwrap();
        self.store.commit(tx).await.unwrap();
    }

    /// Holds the module's lock: shared as an enqueue does, or exclusive as a purge does.
    async fn hold(&self, shared: bool) -> HouseholdTx {
        let mut tx = self.core_tx().await;
        take(&mut tx, self.household, shared).await;
        tx
    }

    async fn rows(&self) -> i64 {
        let mut tx = self.core_tx().await;
        let rows = sqlx::query_scalar("SELECT count(*) FROM core.probe")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        rows
    }

    /// Waits until a transaction of this database waits for an advisory lock.
    async fn lock_waiter(&self) {
        for _ in 0..500 {
            let mut tx = self.db.db().instance_tx().await.unwrap();
            let waiters: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM pg_locks l JOIN pg_database d ON d.oid = l.database \
                 WHERE d.datname = current_database() AND l.locktype = 'advisory' \
                 AND NOT l.granted",
            )
            .fetch_one(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            if waiters > 0 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("nothing waited for the lock");
    }
}

async fn write(tx: &mut HouseholdTx) {
    let household = tx.household();
    sqlx::query("INSERT INTO core.probe VALUES ($1)")
        .bind(household)
        .execute(tx.conn())
        .await
        .unwrap();
}

async fn take(tx: &mut HouseholdTx, household: HouseholdId, shared: bool) {
    let lock = if shared {
        "SELECT pg_advisory_xact_lock_shared(hashtextextended($1, 0))"
    } else {
        "SELECT pg_advisory_xact_lock(hashtextextended($1, 0))"
    };
    sqlx::query(lock)
        .bind(module_lock_name(household, "notes"))
        .execute(tx.conn())
        .await
        .unwrap();
}

fn is(problem: &Problem, core: CoreProblem) -> bool {
    problem.type_uri() == core.type_uri()
}

#[tokio::test]
async fn a_write_admitted_before_the_disable_does_not_commit() {
    let fx = Fixture::new().await;
    let writer = fx.writer().await;
    fx.choose(false).await;

    let refused = writer.commit().await.unwrap_err();

    assert!(is(&refused, CoreProblem::NotFound), "{refused:?}");
    assert_eq!(fx.rows().await, 0);
}

#[tokio::test]
async fn a_write_does_not_wait_for_a_running_purge() {
    let fx = Fixture::new().await;
    let writer = fx.writer().await;
    fx.choose(false).await;
    let purging = fx.hold(false).await;

    let refused = tokio::time::timeout(Duration::from_secs(1), writer.commit())
        .await
        .unwrap()
        .unwrap_err();

    assert!(is(&refused, CoreProblem::NotFound), "{refused:?}");
    purging.rollback().await.unwrap();
}

#[tokio::test]
async fn a_normal_write_commits_and_so_does_a_job_of_a_module_turned_off() {
    let fx = Fixture::new().await;
    fx.writer().await.commit().await.unwrap();
    fx.choose(false).await;
    let mut job = fx
        .begin(&TxScope::for_job(fx.household, "notes.index"))
        .await;
    write(&mut job).await;

    job.commit().await.unwrap();

    assert_eq!(fx.rows().await, 2);
}

#[tokio::test]
async fn a_read_takes_no_lock() {
    let fx = Fixture::new().await;
    let mut reader = fx.begin(&fx.request()).await;
    sqlx::query("SELECT count(*) FROM core.probe")
        .execute(reader.conn())
        .await
        .unwrap();
    let held = fx.hold(false).await;

    tokio::time::timeout(Duration::from_secs(1), reader.commit())
        .await
        .unwrap()
        .unwrap();

    held.rollback().await.unwrap();
}

/// What the gate takes it keeps until the commit, so a purge that comes after it waits
/// and then deletes the row.
#[tokio::test]
async fn the_gate_holds_the_lock_until_the_write_committed() {
    let fx = Fixture::new().await;
    let mut writer = fx.writer().await;
    let outcome: String = sqlx::query_scalar("SELECT core.module_write_gate($1, 'notes', $2)")
        .bind(fx.household)
        .bind(module_lock_name(fx.household, "notes"))
        .fetch_one(writer.conn())
        .await
        .unwrap();
    assert_eq!(outcome, "ok");

    let purge = async {
        let mut tx = fx.hold(false).await;
        sqlx::query("DELETE FROM core.probe")
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    };
    let commit = async {
        fx.lock_waiter().await;
        writer.commit().await.unwrap();
    };
    tokio::join!(purge, commit);

    assert_eq!(fx.rows().await, 0);
}

/// An exclusive request that only waits also fails a try-lock. The write waits for it,
/// but not for longer than the bound.
#[tokio::test]
async fn a_waiting_toggle_delays_a_write_only_up_to_the_bound() {
    let fx = Fixture::new().await;
    let long_holder = fx.hold(true).await;
    let mut toggle = fx.core_tx().await;
    let waiting = async {
        take(&mut toggle, fx.household, false).await;
        toggle.commit().await.unwrap();
    };
    let writes = async {
        fx.lock_waiter().await;
        let started = Instant::now();
        let refused = fx.writer().await.commit().await.unwrap_err();
        assert!(is(&refused, CoreProblem::NotReady), "{refused:?}");
        assert!(started.elapsed() >= Duration::from_secs(2));

        let writer = fx.writer().await;
        let (committed, ()) = tokio::join!(writer.commit(), async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            long_holder.rollback().await.unwrap();
        });
        committed.unwrap();
    };

    tokio::join!(waiting, writes);

    assert_eq!(fx.rows().await, 1);
}

/// A long holder that needs a row the writer holds would close a circle through the
/// waiting toggle; PostgreSQL lets the writer go first.
#[tokio::test]
async fn a_writer_behind_a_waiting_toggle_is_not_deadlocked_by_the_holder() {
    let fx = Fixture::new().await;
    fx.writer().await.commit().await.unwrap();
    let mut long_holder = fx.hold(true).await;
    let mut writer = fx.begin(&fx.request()).await;
    sqlx::query("UPDATE core.probe SET household_id = household_id")
        .execute(writer.conn())
        .await
        .unwrap();
    let mut toggle = fx.core_tx().await;
    let toggling = take(&mut toggle, fx.household, false);
    let holder = async {
        fx.lock_waiter().await;
        sqlx::query("UPDATE core.probe SET household_id = household_id")
            .execute(long_holder.conn())
            .await
            .unwrap();
        long_holder.commit().await.unwrap();
    };
    let commit = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        writer.commit().await
    };

    let ((), (), committed) = tokio::join!(toggling, holder, commit);

    committed.unwrap();
}

/// A snapshot from before the lock would read the choice as it was.
#[tokio::test]
async fn the_gate_refuses_a_transaction_that_is_not_read_committed() {
    let fx = Fixture::new().await;
    let mut connection = fx.db.db().pool().begin().await.unwrap();
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ")
        .execute(&mut *connection)
        .await
        .unwrap();
    sqlx::query("SELECT pg_current_xact_id()")
        .execute(&mut *connection)
        .await
        .unwrap();

    let outcome: String = sqlx::query_scalar("SELECT core.module_write_gate($1, 'notes', $2)")
        .bind(fx.household)
        .bind(module_lock_name(fx.household, "notes"))
        .fetch_one(&mut *connection)
        .await
        .unwrap();

    assert_eq!(outcome, "isolation");
}
