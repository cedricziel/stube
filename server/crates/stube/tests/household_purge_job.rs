//! The daily job that deletes a household's data 30 days after its deletion
//! (household-deletion design D1, D2).
#![expect(clippy::unwrap_used, reason = "fixture failures abort the test")]

#[path = "common/log.rs"]
mod log;

use std::sync::Arc;

use log::Log;
use stube::exports::Contexts;
use stube::household_purge::{self, PurgeError};
use stube::household_purge_job::Api;
use stube_blobs::store::{BlobStore, StoreSettings};
use stube_blobs::{Backend, BlobsConfig};
use stube_db::migrate::migrate;
use stube_db::testing::TestDb;
use stube_sdk::db::sqlx::{self, AssertSqlSafe, PgPool};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{
    BoxFuture, Contributions, CoreProblem, HouseholdId, Manifest, Module, ModuleCtx, ModuleError,
    Problem, PurgeHook,
};

struct Fixture {
    test_db: TestDb,
    admin: PgPool,
    dir: tempfile::TempDir,
    api: Api,
}

impl Fixture {
    async fn new() -> Self {
        Self::with(TestDb::migrated().await.unwrap(), vec![]).await
    }

    async fn with(test_db: TestDb, modules: Vec<Box<dyn Module>>) -> Self {
        let db = test_db.db().clone();
        let sources = [stube_db::core_migrations(), stube_blobs::migrations()];
        migrate(&db, &sources).await.unwrap();
        let sql = "CREATE SCHEMA m_old; \
                   CREATE TABLE m_old.notes (household_id uuid NOT NULL, body text NOT NULL)";
        sqlx::raw_sql(sql).execute(db.pool()).await.unwrap();
        let admin = PgPool::connect(test_db.admin_url()).await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let config = BlobsConfig::default();
        let backend = Backend::open(&config, &dir.path().join("data"))
            .await
            .unwrap();
        let blobs = BlobStore::new(db.clone(), backend, StoreSettings::from(&config));
        blobs.check_storage().await.unwrap();
        let contexts = Contexts::default();
        for module in &modules {
            let context = stube_testkit::fakes::context(&module.manifest()).unwrap();
            contexts.register(&context);
        }
        let contributions = Arc::new(stube::server::contributions_for(modules).unwrap());
        let api = Api::new(db, blobs, contributions, contexts);
        Self {
            test_db,
            admin,
            dir,
            api,
        }
    }

    /// A household with a row and two files, deleted `days` ago.
    async fn deleted(&self, name: &str, days: i32) -> HouseholdId {
        let id = HouseholdId::new();
        sqlx::query("INSERT INTO core.households (id, name) VALUES ($1, $2)")
            .bind(id)
            .bind(name)
            .execute(&self.admin)
            .await
            .unwrap();
        self.add_note(id).await;
        for folder in self.folders(id) {
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("holiday.jpg"), "pixels").unwrap();
        }
        self.age(id, days, days).await;
        id
    }

    async fn add_note(&self, id: HouseholdId) {
        sqlx::query("INSERT INTO m_old.notes (household_id, body) VALUES ($1, $2)")
            .bind(id)
            .bind("dear diary")
            .execute(&self.admin)
            .await
            .unwrap();
    }

    async fn age(&self, id: HouseholdId, deleted: i32, tracked: i32) {
        sqlx::query(
            "UPDATE core.households SET deleted_at = now() - make_interval(days => $2), \
             tracked_since = now() - make_interval(days => $3) WHERE id = $1",
        )
        .bind(id)
        .bind(deleted)
        .bind(tracked)
        .execute(&self.admin)
        .await
        .unwrap();
    }

    fn folders(&self, id: HouseholdId) -> [std::path::PathBuf; 2] {
        ["blobs/v1", "staging"].map(|folder| {
            let folder = self.dir.path().join("data").join(folder);
            folder.join(id.uuid().to_string())
        })
    }

    /// The household, its rows and its folders that are there.
    async fn left(&self, id: HouseholdId) -> (bool, i64, usize) {
        let (household, notes) = sqlx::query_as(
            "SELECT EXISTS (SELECT 1 FROM core.households WHERE id = $1), \
             (SELECT count(*) FROM m_old.notes WHERE household_id = $1)",
        )
        .bind(id)
        .fetch_one(&self.admin)
        .await
        .unwrap();
        let folders = self.folders(id).iter().filter(|f| f.exists()).count();
        (household, notes, folders)
    }

    async fn run(&self) -> bool {
        self.api.run().await.unwrap()
    }
}

const ALL: (bool, i64, usize) = (true, 1, 2);
const NOTHING: (bool, i64, usize) = (false, 0, 0);

#[tokio::test]
async fn a_household_goes_after_30_days() {
    let f = Fixture::new().await;
    let home = f.deleted("Home", 30).await;
    assert!(!f.run().await);
    assert_eq!(f.left(home).await, NOTHING);
}

#[tokio::test]
async fn it_stays_before_that() {
    let f = Fixture::new().await;
    let home = f.deleted("Home", 29).await;
    assert!(!f.run().await);
    assert_eq!(f.left(home).await, ALL);
    let started = household_purge::start(f.test_db.db(), home).await;
    assert!(matches!(started, Err(PurgeError::NotDeleted)));
}

#[tokio::test]
async fn time_starts_with_the_update_for_older_deletions() {
    let test_db = TestDb::new().await.unwrap();
    let before = stube_db::testing::core_migrations_until(17);
    migrate(test_db.db(), &[before]).await.unwrap();
    let home = HouseholdId::new();
    let admin = PgPool::connect(test_db.admin_url()).await.unwrap();
    sqlx::query(
        "INSERT INTO core.households (id, name, deleted_at) \
         VALUES ($1, 'Home', now() - interval '90 days')",
    )
    .bind(home)
    .execute(&admin)
    .await
    .unwrap();

    let f = Fixture::with(test_db, vec![]).await;
    f.add_note(home).await;
    assert!(!f.run().await);
    assert_eq!(f.left(home).await, (true, 1, 0));

    f.age(home, 120, 30).await;
    assert!(!f.run().await);
    assert_eq!(f.left(home).await, NOTHING);
}

#[tokio::test]
async fn an_interrupted_purge_finishes() {
    let f = Fixture::new().await;
    let home = f.deleted("Home", 30).await;
    let db = f.test_db.db();
    household_purge::start(db, home).await.unwrap();
    household_purge::delete_rows(db, home).await.unwrap();
    assert_eq!(f.left(home).await, (true, 0, 2));
    assert!(!f.run().await);
    assert_eq!(f.left(home).await, NOTHING);
}

/// A household whose files cannot be reached keeps its row, or nothing would name them.
#[tokio::test]
async fn a_purge_waits_for_a_storage_that_is_away() {
    let f = Fixture::new().await;
    let home = f.deleted("Home", 30).await;
    let (data, away) = (f.dir.path().join("data"), f.dir.path().join("away"));
    std::fs::rename(&data, &away).unwrap();
    assert!(f.run().await);
    assert_eq!(f.left(home).await, (true, 1, 0));
    std::fs::rename(&away, &data).unwrap();
    assert!(!f.run().await);
    assert_eq!(f.left(home).await, NOTHING);
}

#[tokio::test]
async fn one_failure_does_not_stop_the_others() {
    let log = Log::start();
    let f = Fixture::new().await;
    sqlx::raw_sql(AssertSqlSafe(
        "CREATE FUNCTION m_old.refuse() RETURNS trigger LANGUAGE plpgsql AS \
         $$ BEGIN RAISE EXCEPTION '%', OLD.body; END $$; \
         CREATE TABLE m_old.stuck (household_id uuid NOT NULL, body text NOT NULL); \
         CREATE TRIGGER stuck BEFORE DELETE ON m_old.stuck \
         FOR EACH ROW EXECUTE FUNCTION m_old.refuse()",
    ))
    .execute(f.test_db.db().pool())
    .await
    .unwrap();
    let stuck = f.deleted("Home", 40).await;
    sqlx::query("INSERT INTO m_old.stuck (household_id, body) VALUES ($1, $2)")
        .bind(stuck)
        .bind("rent 2027.pdf")
        .execute(&f.admin)
        .await
        .unwrap();
    let other = f.deleted("Other", 30).await;

    assert!(f.run().await);
    assert!(f.run().await);
    assert!(f.left(stuck).await.0);
    assert_eq!(f.left(other).await, NOTHING);
    // Every run says it again, with the table and the kind of error.
    let text = log.text();
    let failures = text.lines().filter(|line| {
        line.contains("household purge failed")
            && line.contains(&stuck.uuid().to_string())
            && line.contains("m_old.stuck")
            && line.contains("P0001")
    });
    assert_eq!(failures.count(), 2);
    log.holds_none_of(&["rent 2027.pdf"]);

    sqlx::raw_sql("DROP TRIGGER stuck ON m_old.stuck")
        .execute(f.test_db.db().pool())
        .await
        .unwrap();
    assert!(!f.run().await);
    assert_eq!(f.left(stuck).await, NOTHING);
}

#[tokio::test]
async fn a_second_deletion_starts_the_30_days_again() {
    let f = Fixture::new().await;
    let home = f.deleted("Home", 0).await;
    f.age(home, 0, 400).await;
    assert!(!f.run().await);
    assert_eq!(f.left(home).await, ALL);
}

#[tokio::test]
async fn the_log_names_no_content() {
    let log = Log::start();
    let f = Fixture::new().await;
    let home = f.deleted("The Millers", 30).await;
    assert!(!f.run().await);
    let text = log.text();
    let id = home.uuid().to_string();
    let of_home = |message: &str| {
        let mut lines = text.lines();
        lines.find(|line| line.contains(&id) && line.contains(message))
    };
    assert!(of_home("household purge started").is_some());
    let finished = of_home("household purge finished").unwrap();
    for count in ["rows=1", "tables=1", "files=2"] {
        assert!(finished.contains(count), "{finished}");
    }
    log.holds_none_of(&["the millers", "dear diary", "holiday.jpg"]);
}

/// Deletes one note, or refuses while the household has none.
struct Hook;

impl PurgeHook for Hook {
    fn purge<'a>(
        &'a self,
        _: &'a ModuleCtx,
        tx: &'a mut HouseholdTx,
    ) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async move {
            let household = tx.household();
            let done = sqlx::query("DELETE FROM m_old.notes WHERE household_id = $1")
                .bind(household)
                .execute(tx.conn())
                .await
                .map_err(|error| Problem::internal(&error))?;
            if done.rows_affected() == 0 {
                return Err(Problem::core(CoreProblem::Conflict));
            }
            Ok(())
        })
    }
}

struct Old;

impl Module for Old {
    fn manifest(&self) -> Manifest {
        Manifest::new("old", "1.0.0")
            .contract("^1")
            .default_enabled(true)
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        let hook: Box<dyn PurgeHook> = Box::new(Hook);
        contributions.add(hook);
        Ok(())
    }
}

/// A module's own purge comes before the files and rows, and the household waits for it.
#[tokio::test]
async fn a_modules_own_purge_runs_first() {
    let test_db = TestDb::migrated().await.unwrap();
    let f = Fixture::with(test_db, vec![Box::new(Old)]).await;
    let home = f.deleted("Home", 30).await;
    sqlx::query("DELETE FROM m_old.notes")
        .execute(&f.admin)
        .await
        .unwrap();
    assert!(f.run().await);
    assert_eq!(f.left(home).await, (true, 0, 2));
    f.add_note(home).await;
    assert!(!f.run().await);
    assert_eq!(f.left(home).await, NOTHING);
}
