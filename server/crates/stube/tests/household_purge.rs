//! Emptying a deleted household's rows (household-deletion design D3).
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

#[path = "common/full_schema.rs"]
mod full_schema;

use full_schema::migrate_full_schema;
use stube::household_purge::{self, PurgeError};
use stube_db::households::Households;
use stube_db::testing::TestDb;
use stube_db::{Db, ModuleTxSource};
use stube_sdk::HouseholdId;
use stube_sdk::db::sqlx::{self, AssertSqlSafe, Connection as _, PgConnection};
use stube_sdk::scope::{TxScope, TxSource as _};

struct Fixture {
    test_db: TestDb,
    admin: PgConnection,
    home: HouseholdId,
}

impl Fixture {
    async fn new() -> Self {
        let test_db = TestDb::new().await.unwrap();
        migrate_full_schema(test_db.db()).await;
        let admin = PgConnection::connect(test_db.admin_url()).await.unwrap();
        let households = Households::new(test_db.db().clone());
        Self {
            home: households.create("Home").await.unwrap().id,
            admin,
            test_db,
        }
    }

    fn db(&self) -> &Db {
        self.test_db.db()
    }

    /// Runs `sql` with the household as `$1`, as a module's transaction of it does.
    async fn write(&self, household: HouseholdId, sql: &'static str) {
        let source = ModuleTxSource::core(self.db().clone());
        let scope = TxScope::for_job(household, "test");
        let mut tx = source.begin(&scope).await.unwrap();
        let query = sqlx::query(sql).bind(household);
        query.execute(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
    }

    async fn delete_home(&self) {
        let households = Households::new(self.db().clone());
        households.soft_delete(self.home).await.unwrap();
        household_purge::start(self.db(), self.home).await.unwrap();
    }

    async fn count(&mut self, table: &str, household: HouseholdId) -> i64 {
        let sql = format!("SELECT count(*) FROM {table} WHERE household_id = $1");
        let query = sqlx::query_scalar(AssertSqlSafe(sql)).bind(household);
        query.fetch_one(&mut self.admin).await.unwrap()
    }
}

#[tokio::test]
async fn sweep_refuses_an_active_household() {
    let mut f = Fixture::new().await;
    f.write(
        f.home,
        "INSERT INTO core.settings (household_id, module_id, value) VALUES ($1, 'files', '{}')",
    )
    .await;
    let active = household_purge::start(f.db(), f.home).await;
    assert!(matches!(active, Err(PurgeError::NotDeleted)), "{active:?}");
    let households = Households::new(f.db().clone());
    for deleted in [false, true] {
        if deleted {
            households.soft_delete(f.home).await.unwrap();
        }
        let row = household_purge::delete_household_row(f.db(), f.home).await;
        assert!(matches!(row, Err(PurgeError::NotStarted)), "{row:?}");
    }
    assert_eq!(f.count("core.settings", f.home).await, 1);
}

#[tokio::test]
async fn the_household_row_goes_last() {
    let mut f = Fixture::new().await;
    f.write(
        f.home,
        "INSERT INTO core.authz_tuples (id, household_id, object_type, object_id, relation, \
           subject_type, subject_id) \
         VALUES (gen_random_uuid(), $1, 'files/folder', gen_random_uuid(), 'viewer', \
           'core/account', gen_random_uuid())",
    )
    .await;
    f.delete_home().await;

    let early = household_purge::delete_household_row(f.db(), f.home).await;
    assert!(matches!(early, Err(PurgeError::Table { .. })), "{early:?}");
    // The second has the revision that the first writes.
    for sql in [
        "DELETE FROM core.authz_tuples",
        "DELETE FROM core.authz_revisions",
    ] {
        sqlx::query(sql).execute(&mut f.admin).await.unwrap();
    }
    household_purge::delete_household_row(f.db(), f.home)
        .await
        .unwrap();

    let households = Households::new(f.db().clone());
    assert!(households.get(f.home).await.unwrap().is_none());
}
