//! Emptying a deleted household's rows (household-deletion design D3).
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

#[path = "common/full_schema.rs"]
mod full_schema;

use full_schema::migrate_full_schema;
use stube::household_purge::{self, Deleted, PurgeError};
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
    other: HouseholdId,
}

impl Fixture {
    async fn new() -> Self {
        let test_db = TestDb::new().await.unwrap();
        migrate_full_schema(test_db.db()).await;
        let admin = PgConnection::connect(test_db.admin_url()).await.unwrap();
        let households = Households::new(test_db.db().clone());
        Self {
            home: households.create("Home").await.unwrap().id,
            other: households.create("Other").await.unwrap().id,
            admin,
            test_db,
        }
    }

    fn db(&self) -> &Db {
        self.test_db.db()
    }

    /// Creates `tables` as the schema of a module that this server does not have.
    async fn module(&self, tables: &str) {
        let sql = format!("CREATE SCHEMA m_gone; SET search_path = m_gone, core; {tables}");
        let mut conn = self.db().pool().acquire().await.unwrap();
        sqlx::raw_sql(AssertSqlSafe(sql))
            .execute(&mut *conn)
            .await
            .unwrap();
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

    async fn sweep(&self) -> Result<Deleted, PurgeError> {
        household_purge::delete_rows(self.db(), self.home).await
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
        let rows = f.sweep().await;
        assert!(matches!(rows, Err(PurgeError::NotStarted)), "{rows:?}");
        let row = household_purge::delete_household_row(f.db(), f.home).await;
        assert!(matches!(row, Err(PurgeError::NotStarted)), "{row:?}");
    }
    assert_eq!(f.count("core.settings", f.home).await, 1);
}

#[tokio::test]
async fn sweep_covers_a_module_that_is_not_installed() {
    let mut f = Fixture::new().await;
    f.module(
        "CREATE TABLE a_parents (household_id uuid NOT NULL, id int NOT NULL, \
           parent int, PRIMARY KEY (household_id, id), \
           FOREIGN KEY (household_id, parent) REFERENCES a_parents); \
         CREATE TABLE b_children (household_id uuid NOT NULL, parent int NOT NULL, \
           FOREIGN KEY (household_id, parent) REFERENCES a_parents); \
         SELECT core.enable_tenant_isolation('a_parents'); \
         SELECT core.enable_tenant_isolation('b_children');",
    )
    .await;
    for household in [f.home, f.other] {
        f.write(
            household,
            "INSERT INTO m_gone.a_parents VALUES ($1, 1, NULL), ($1, 2, 1)",
        )
        .await;
        f.write(household, "INSERT INTO m_gone.b_children VALUES ($1, 2)")
            .await;
    }
    f.delete_home().await;

    f.sweep().await.unwrap();

    for (table, other) in [("m_gone.a_parents", 2), ("m_gone.b_children", 1)] {
        assert_eq!(f.count(table, f.home).await, 0, "{table}");
        assert_eq!(f.count(table, f.other).await, other, "{table}");
    }
}

#[tokio::test]
async fn rows_that_a_deletion_writes_go_too() {
    let mut f = Fixture::new().await;
    f.module(
        "CREATE TABLE a_log (household_id uuid NOT NULL); \
         CREATE TABLE b_notes (household_id uuid NOT NULL); \
         SELECT core.enable_tenant_isolation('a_log'); \
         SELECT core.enable_tenant_isolation('b_notes'); \
         CREATE FUNCTION log_it() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN INSERT INTO m_gone.a_log VALUES (OLD.household_id); RETURN NULL; END $$; \
         CREATE TRIGGER logged AFTER DELETE ON b_notes \
           FOR EACH ROW EXECUTE FUNCTION log_it();",
    )
    .await;
    f.write(f.home, "INSERT INTO m_gone.b_notes VALUES ($1)")
        .await;
    f.delete_home().await;

    let deleted = f.sweep().await.unwrap();

    assert_eq!(deleted, Deleted { rows: 2, tables: 2 });
    assert_eq!(f.count("m_gone.a_log", f.home).await, 0);
}

#[tokio::test]
async fn an_interrupted_sweep_goes_on_in_batches() {
    let mut f = Fixture::new().await;
    f.module(
        "CREATE TABLE a_rows (household_id uuid NOT NULL); \
         CREATE TABLE b_stuck (household_id uuid NOT NULL); \
         CREATE TABLE sizes (size bigint NOT NULL); \
         SELECT core.enable_tenant_isolation('a_rows'); \
         SELECT core.enable_tenant_isolation('b_stuck'); \
         CREATE FUNCTION measure() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN INSERT INTO m_gone.sizes SELECT count(*) FROM gone; RETURN NULL; END $$; \
         CREATE TRIGGER measured AFTER DELETE ON a_rows REFERENCING OLD TABLE AS gone \
           FOR EACH STATEMENT EXECUTE FUNCTION measure(); \
         CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN RAISE EXCEPTION 'Rent 2027.pdf'; END $$; \
         CREATE TRIGGER stuck BEFORE DELETE ON b_stuck \
           FOR EACH ROW EXECUTE FUNCTION refuse();",
    )
    .await;
    f.write(
        f.home,
        "INSERT INTO m_gone.a_rows SELECT $1 FROM generate_series(1, 2500)",
    )
    .await;
    f.write(f.home, "INSERT INTO m_gone.b_stuck VALUES ($1)")
        .await;
    f.delete_home().await;

    let failed = f.sweep().await.unwrap_err();

    // The cause never quotes a row.
    assert_eq!(
        failed.to_string(),
        "deleting rows of m_gone.b_stuck failed: SQLSTATE P0001"
    );
    assert_eq!(f.count("m_gone.a_rows", f.home).await, 0);
    let sizes: Vec<i64> = sqlx::query_scalar("SELECT size FROM m_gone.sizes")
        .fetch_all(&mut f.admin)
        .await
        .unwrap();
    assert_eq!(sizes, [1000, 1000, 500]);

    sqlx::query("DROP TRIGGER stuck ON m_gone.b_stuck")
        .execute(&mut f.admin)
        .await
        .unwrap();
    let deleted = f.sweep().await.unwrap();
    assert_eq!(deleted, Deleted { rows: 1, tables: 1 });
}

#[tokio::test]
async fn the_household_row_goes_last() {
    let f = Fixture::new().await;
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
    f.sweep().await.unwrap();
    household_purge::delete_household_row(f.db(), f.home)
        .await
        .unwrap();

    let households = Households::new(f.db().clone());
    assert!(households.get(f.home).await.unwrap().is_none());
}
