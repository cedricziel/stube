//! Emptying a deleted household's rows (household-deletion design D3).
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

#[path = "common/full_schema.rs"]
mod full_schema;

use std::collections::BTreeMap;

use full_schema::migrate_full_schema;
use stube::household_purge::{self, Deleted, PurgeError};
use stube_db::households::Households;
use stube_db::testing::TestDb;
use stube_db::{Db, ModuleTxSource};
use stube_sdk::HouseholdId;
use stube_sdk::db::sqlx::{self, AssertSqlSafe, Connection as _, PgConnection};
use stube_sdk::scope::{TxScope, TxSource as _};

/// The tables with a `household_id` when this test was written.
const AT_LEAST: usize = 142;

const TABLES: &str = "SELECT format('%I.%I', n.nspname, c.relname) \
     FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
     JOIN pg_attribute a ON a.attrelid = c.oid AND a.attname = 'household_id' \
     WHERE c.relkind IN ('r', 'p') AND NOT c.relispartition \
       AND (n.nspname = 'core' OR n.nspname LIKE 'm\\_%') ORDER BY 1";

/// `fill(household)` writes one row into every table of `TABLES`. Only the keys have
/// values, so checks, other required columns and foreign keys do not apply.
const FILL: &str = r"
CREATE FUNCTION pg_temp.fill(household uuid) RETURNS void LANGUAGE plpgsql AS $$
DECLARE t record; col record; names text; vals text;
BEGIN
  FOR t IN
    SELECT c.oid, c.oid::regclass AS name FROM pg_class c
    JOIN pg_namespace n ON n.oid = c.relnamespace
    JOIN pg_attribute a ON a.attrelid = c.oid AND a.attname = 'household_id'
    WHERE c.relkind IN ('r', 'p') AND NOT c.relispartition
      AND (n.nspname = 'core' OR n.nspname LIKE 'm\_%')
  LOOP
    FOR col IN SELECT conname FROM pg_constraint
      WHERE conrelid = t.oid AND contype = 'c'
    LOOP
      EXECUTE format('ALTER TABLE %s DROP CONSTRAINT %I', t.name, col.conname);
    END LOOP;
    names := ''; vals := '';
    FOR col IN SELECT a.attname, a.attnotnull, format_type(a.atttypid, NULL) AS type,
        a.attname = 'household_id' OR EXISTS (SELECT 1 FROM pg_index i
          WHERE i.indrelid = t.oid AND i.indisunique AND a.attnum = ANY (i.indkey)) AS key
      FROM pg_attribute a WHERE a.attrelid = t.oid AND a.attnum > 0
        AND NOT a.attisdropped AND a.attgenerated = '' AND a.attidentity = ''
    LOOP
      IF NOT col.key THEN
        IF col.attnotnull THEN
          EXECUTE format('ALTER TABLE %s ALTER COLUMN %I DROP NOT NULL', t.name, col.attname);
        END IF;
        CONTINUE;
      END IF;
      names := names || format(', %I', col.attname);
      vals := vals || ', ' || CASE
        WHEN col.attname = 'household_id' THEN quote_literal(household)
        WHEN col.type = 'uuid' THEN 'gen_random_uuid()'
        WHEN col.type = 'bytea' THEN 'uuid_send(gen_random_uuid())'
        WHEN col.type LIKE 'timestamp%' THEN 'now()'
        WHEN col.type IN ('smallint', 'integer', 'bigint') THEN '(random() * 30000)::int'
        ELSE 'md5(random()::text)' END;
    END LOOP;
    EXECUTE format('INSERT INTO %s (%s) VALUES (%s)',
      t.name, substr(names, 3), substr(vals, 3));
  END LOOP;
END $$;
SET session_replication_role = replica;";

/// A count and a digest of a household's rows, for each table.
type Rows = BTreeMap<String, (i64, String)>;

async fn rows(admin: &mut PgConnection, household: HouseholdId) -> Rows {
    let tables: Vec<String> = sqlx::query_scalar(TABLES)
        .fetch_all(&mut *admin)
        .await
        .unwrap();
    let mut all = Rows::new();
    for table in tables {
        let sql = format!(
            "SELECT count(*), md5(coalesce(string_agg(t::text, ' ' ORDER BY t::text), '')) \
             FROM {table} t WHERE household_id = $1"
        );
        let found = sqlx::query_as(AssertSqlSafe(sql))
            .bind(household)
            .fetch_one(&mut *admin)
            .await
            .unwrap();
        all.insert(table, found);
    }
    all
}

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

    /// Writes one row of both households into every table.
    async fn fill(&mut self) {
        sqlx::raw_sql(FILL).execute(&mut self.admin).await.unwrap();
        for household in [self.home, self.other] {
            sqlx::query("SELECT pg_temp.fill($1)")
                .bind(household)
                .execute(&mut self.admin)
                .await
                .unwrap();
            let rows = rows(&mut self.admin, household).await;
            assert!(rows.len() >= AT_LEAST, "only {} tables", rows.len());
            let empty: Vec<_> = rows.iter().filter(|(_, (count, _))| *count == 0).collect();
            assert!(empty.is_empty(), "{empty:?}");
        }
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
        let mut tx = self.db().instance_tx().await.unwrap();
        sqlx::query(
            "UPDATE core.households SET deleted_at = now() - interval '30 days', \
                    tracked_since = now() - interval '30 days' WHERE id = $1",
        )
        .bind(self.home)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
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
async fn sweep_empties_every_table_with_a_household_id() {
    let mut f = Fixture::new().await;
    f.fill().await;
    f.delete_home().await;

    let deleted = f.sweep().await.unwrap();

    assert!(deleted.rows >= AT_LEAST as u64, "{deleted:?}");
    let mut left = rows(&mut f.admin, f.home).await;
    left.retain(|_, (count, _)| *count > 0);
    assert!(left.is_empty(), "{left:?}");
}

#[tokio::test]
async fn sweep_leaves_the_other_household() {
    let mut f = Fixture::new().await;
    f.fill().await;
    f.delete_home().await;
    let before = rows(&mut f.admin, f.other).await;

    f.sweep().await.unwrap();
    household_purge::delete_household_row(f.db(), f.home)
        .await
        .unwrap();

    assert_eq!(rows(&mut f.admin, f.other).await, before);
    let households = Households::new(f.db().clone());
    assert!(households.get(f.home).await.unwrap().is_none());
    assert!(households.get(f.other).await.unwrap().is_some());
}

/// Rows that refer to each other go in one statement, so PostgreSQL looks for the children
/// of each deleted row. Without an index that takes hours for a large household.
#[tokio::test]
async fn a_table_that_refers_to_itself_has_an_index_for_it() {
    let mut f = Fixture::new().await;
    let missing: Vec<String> = sqlx::query_scalar(
        "SELECT con.conrelid::regclass::text || ' ' || con.conname FROM pg_constraint con \
         WHERE con.contype = 'f' AND con.conrelid = con.confrelid AND NOT EXISTS ( \
           SELECT 1 FROM pg_index i WHERE i.indrelid = con.conrelid AND i.indisvalid \
             AND (i.indkey::int2[])[0:cardinality(con.conkey) - 1] @> con.conkey \
             AND (i.indpred IS NULL OR pg_get_expr(i.indpred, i.indrelid) ~ '^\\(\\w+ IS NOT NULL\\)$'))",
    )
    .fetch_all(&mut f.admin)
    .await
    .unwrap();
    assert!(missing.is_empty(), "{missing:?}");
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
