//! Household and module purges (search-and-activity D9): [`purge_module`], run inside the
//! module purge's transaction, and the `core.search-household-purge` instance job with the
//! subscriber that hands it off.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use sqlx::AssertSqlSafe;
use stube_sdk::events::{
    DeliveryTx, EventEnvelope, EventHandler, EventSubscriber, SubscriberScope,
};
use stube_sdk::jobs::{EnqueueRequest, ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome};
use stube_sdk::{
    BoxFuture, Contributions, CoreProblem, HouseholdId, HouseholdTx, Problem, SearchError,
};

use crate::index::{ApiHandle, SearchService};

/// The instance job that deletes a household's search rows.
pub(crate) const SEARCH_HOUSEHOLD_PURGE_JOB: &str = "core.search-household-purge";

/// No longer enqueued. It and the `core.search-module-purged` subscriber stay as no-ops,
/// so that a job or a delivery position of an earlier build is neither an unknown kind nor
/// a stuck lane; remove both one release after [`purge_module`] shipped.
pub(crate) const SEARCH_MODULE_PURGE_JOB: &str = "core.search-module-purge";

/// The rows one purge transaction deletes per table.
const BATCH: i64 = 1_000;

/// Every table of this change, for the household purge.
const HOUSEHOLD_TABLES: [&str; 8] = [
    "core.search_settings",
    "core.search_pending",
    "core.search_documents",
    "core.search_tombstones",
    "core.search_embeddings",
    "core.search_reindex_runs",
    "core.search_source_versions",
    "core.activities",
];

/// The tables that carry a module's kind, for the module purge, in the order it deletes
/// them. Embeddings go with their documents.
///
/// The queue comes first: deleting a row a drain has claimed waits for that drain, and the
/// later statements then see what it indexed.
const MODULE_TABLES: [(&str, &str); 5] = [
    ("core.search_pending", "kind"),
    ("core.search_tombstones", "kind"),
    ("core.search_documents", "kind"),
    ("core.search_source_versions", "kind"),
    ("core.activities", "object_kind"),
];

/// Deletes the search documents, tombstones, queued rows and activities of `module` in
/// `tx`'s household. Call it in the transaction that purges the module's data, under the
/// module's lock, so nothing is left to delete once the module can be turned on again.
///
/// # Errors
///
/// `internal` when the database fails.
pub async fn purge_module(tx: &mut HouseholdTx, module: &str) -> Result<(), Problem> {
    for (table, column) in MODULE_TABLES {
        let sql =
            format!("DELETE FROM {table} WHERE household_id = $1 AND starts_with({column}, $2)");
        sqlx::query(AssertSqlSafe(sql))
            .bind(tx.household())
            .bind(format!("{module}/"))
            .execute(tx.conn())
            .await
            .map_err(|error| {
                tracing::warn!(%error, module, "purging a module's search rows failed");
                Problem::core(CoreProblem::Internal)
            })?;
    }
    Ok(())
}

impl SearchService {
    /// Enqueues the instance purge for `household`; deduplicated per household.
    ///
    /// # Errors
    ///
    /// [`SearchError::Storage`] when the job cannot be written.
    pub(crate) async fn enqueue_household_purge(
        &self,
        conn: &mut sqlx::PgConnection,
        household: HouseholdId,
    ) -> Result<(), SearchError> {
        let payload = json!({ "household": household.uuid().to_string() }).to_string();
        stube_jobs::enqueue_instance_in(
            conn,
            &self.registry,
            EnqueueRequest::new(SEARCH_HOUSEHOLD_PURGE_JOB, payload)
                .dedup_key(format!("household-purge:{household}")),
        )
        .await
        .map(|_| ())
        .map_err(|error| SearchError::Storage(error.to_string()))
    }

    /// One batched round over every table of `household`; `true` while rows remain.
    ///
    /// # Errors
    ///
    /// The database failed.
    pub(crate) async fn purge_household_batch(
        &self,
        household: HouseholdId,
    ) -> Result<bool, stube_db::DbError> {
        let mut tx = self.db.instance_tx().await?;
        let mut deleted = 0_u64;
        for table in HOUSEHOLD_TABLES {
            let sql = format!(
                "DELETE FROM {table} WHERE ctid IN \
                 (SELECT ctid FROM {table} WHERE household_id = $1 LIMIT $2)"
            );
            deleted += sqlx::query(AssertSqlSafe(sql))
                .bind(household)
                .bind(BATCH)
                .execute(tx.conn())
                .await?
                .rows_affected();
        }
        tx.commit().await?;
        Ok(deleted > 0)
    }
}

/// Handles `dev.stube.core.household.deleted` in instance scope: enqueues the purge only.
#[derive(Debug)]
pub(crate) struct HouseholdDeleted(ApiHandle);

impl EventHandler for HouseholdDeleted {
    fn handle<'a>(
        &'a self,
        tx: &'a mut DeliveryTx,
        ev: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let Some(service) = self.0.get() else {
                return Err(code("not-ready"));
            };
            match service
                .enqueue_household_purge(tx.conn(), ev.household)
                .await
            {
                Ok(()) => Ok(()),
                Err(error) => {
                    tracing::warn!(household = %ev.household, %error, "queueing a household search purge failed");
                    Err(code("search-storage"))
                }
            }
        })
    }
}

/// Takes `dev.stube.core.module.purged` and does nothing; see [`SEARCH_MODULE_PURGE_JOB`].
#[derive(Debug)]
pub(crate) struct ModulePurged;

impl EventHandler for ModulePurged {
    fn handle<'a>(
        &'a self,
        _: &'a mut DeliveryTx,
        _: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async { Ok(()) })
    }
}

/// Runs the instance household purge until no row remains.
#[derive(Debug)]
pub(crate) struct HouseholdPurge(ApiHandle);

impl JobHandler for HouseholdPurge {
    fn run(&self, ctx: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        let handle = self.0.clone();
        Box::pin(async move {
            let Some(service) = handle.get() else {
                return JobOutcome::Retry {
                    after: Some(Duration::from_millis(500)),
                    code: code("not-ready"),
                };
            };
            let Some(household) = household_of(&payload) else {
                return JobOutcome::Permanent {
                    code: code("payload-invalid"),
                };
            };
            if ctx.household().is_some() {
                return JobOutcome::Permanent {
                    code: code("payload-invalid"),
                };
            }
            loop {
                match service.purge_household_batch(household).await {
                    Ok(true) => {}
                    Ok(false) => return JobOutcome::Done,
                    Err(error) => {
                        tracing::warn!(%error, %household, "household search purge failed");
                        return JobOutcome::Retry {
                            after: None,
                            code: code("database-error"),
                        };
                    }
                }
            }
        })
    }
}

/// Succeeds without deleting: the module may be on again. See
/// [`SEARCH_MODULE_PURGE_JOB`].
#[derive(Debug)]
pub(crate) struct ModulePurge;

impl JobHandler for ModulePurge {
    fn run(&self, _: JobCtx, _: String) -> BoxFuture<'static, JobOutcome> {
        Box::pin(async { JobOutcome::Done })
    }
}

fn household_of(payload: &str) -> Option<HouseholdId> {
    let parsed: Value = serde_json::from_str(payload).ok()?;
    let uuid = parsed.get("household")?.as_str()?.parse().ok()?;
    HouseholdId::from_uuid(uuid).ok()
}

/// Adds both purge subscribers and their job kinds.
pub(crate) fn contribute(handle: &ApiHandle, contributions: &mut Contributions) {
    contributions.add(
        EventSubscriber::new(
            "core.search-household-deleted",
            ["dev.stube.core.household.deleted"],
            Arc::new(HouseholdDeleted(handle.clone())),
        )
        .scope(SubscriberScope::Instance),
    );
    contributions.add(EventSubscriber::new(
        "core.search-module-purged",
        ["dev.stube.core.module.purged"],
        Arc::new(ModulePurged),
    ));
    contributions.add(
        JobKind::new(
            SEARCH_HOUSEHOLD_PURGE_JOB,
            Arc::new(HouseholdPurge(handle.clone())),
        )
        .lease(Duration::from_secs(300)),
    );
    contributions.add(
        JobKind::new(SEARCH_MODULE_PURGE_JOB, Arc::new(ModulePurge))
            .lease(Duration::from_secs(300)),
    );
}

fn code(name: &'static str) -> ErrorCode {
    ErrorCode::new(name).unwrap_or(ErrorCode::PANICKED)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use stube_db::ModuleTxSource;
    use stube_db::households::Households;
    use stube_db::migrate::migrate;
    use stube_db::testing::TestDb;
    use stube_jobs::KindRegistry;
    use stube_sdk::contributions::{self, Validators};
    use stube_sdk::events::EventId;
    use stube_sdk::jobs::{JobControl, JobError, JobId, JobOutcome};
    use stube_sdk::{
        BoxFuture, Capability, GlobalId, Manifest, Module, ModulesConfig, Registry, SharedMetrics,
        TxScope,
    };
    use time::OffsetDateTime;
    use uuid::Uuid;

    use stube_sdk::TxSource as _;
    use stube_sdk::search::IndexDocument;

    use super::*;
    use crate::document::StoredDocument;
    use crate::index::{SEARCH_INDEX_JOB, apply_row, claim};
    use crate::{SearchConfig, SearchService};

    /// A module so the `search` capability is provided in the fixture registry.
    struct Notes;

    impl Module for Notes {
        fn manifest(&self) -> Manifest {
            Manifest::new("notes", "0.1.0")
                .contract("^1")
                .capabilities(&[Capability::Search])
        }
    }

    fn contributions() -> stube_sdk::AllContributions {
        let mut registry = Registry::default();
        registry.register(Box::new(Notes)).unwrap();
        registry.provide(Capability::Search);
        let order = registry.resolve(&ModulesConfig::default()).unwrap();
        contributions::collect(&order, &Validators::new())
            .unwrap()
            .contributions
    }

    fn at() -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap()
    }

    /// The handler the fixture never runs through the runner.
    #[derive(Debug)]
    struct Noop;

    impl JobHandler for Noop {
        fn run(&self, _ctx: JobCtx, _payload: String) -> BoxFuture<'static, JobOutcome> {
            Box::pin(async { JobOutcome::Done })
        }
    }

    #[derive(Debug)]
    struct Control;

    impl JobControl for Control {
        fn cancelled(&self) -> BoxFuture<'static, ()> {
            Box::pin(std::future::pending())
        }

        fn complete_in<'a>(
            &'a self,
            _tx: &'a mut HouseholdTx,
        ) -> BoxFuture<'a, Result<(), JobError>> {
            Box::pin(async { Ok(()) })
        }
    }

    struct Fixture {
        /// Holds the throwaway database alive.
        _test_db: TestDb,
        db: stube_db::Db,
        service: Arc<SearchService>,
        handle: ApiHandle,
        tx_source: ModuleTxSource,
        household: HouseholdId,
    }

    impl Fixture {
        async fn new() -> Self {
            let test_db = TestDb::with_max_connections(5).await.unwrap();
            migrate(
                test_db.db(),
                &[
                    stube_db::core_migrations(),
                    stube_jobs::migrations(),
                    crate::migrations(),
                ],
            )
            .await
            .unwrap();
            let household = Households::new(test_db.db().clone())
                .create("home")
                .await
                .unwrap()
                .id;
            let contributions = contributions();
            let mut registry = KindRegistry::from_contributions(&contributions, |_| true);
            registry.register(
                stube_sdk::CORE_ID,
                JobKind::new(SEARCH_INDEX_JOB, Arc::new(Noop)).lease(Duration::from_secs(30)),
            );
            registry.register(
                stube_sdk::CORE_ID,
                JobKind::new(
                    SEARCH_HOUSEHOLD_PURGE_JOB,
                    Arc::new(HouseholdPurge(ApiHandle::default())),
                )
                .lease(Duration::from_secs(30)),
            );
            registry.register(
                stube_sdk::CORE_ID,
                JobKind::new(SEARCH_MODULE_PURGE_JOB, Arc::new(ModulePurge))
                    .lease(Duration::from_secs(30)),
            );
            let registry = Arc::new(registry);
            let service = Arc::new(SearchService::new(
                test_db.db().clone(),
                registry,
                &contributions,
                &SharedMetrics::default(),
                &SearchConfig::default(),
                Arc::new(crate::testing::Grants::default()),
                Arc::new(crate::testing::EnabledModules::for_sources(&contributions)),
            ));
            let handle = ApiHandle::default();
            handle.set(Arc::clone(&service));
            Self {
                tx_source: ModuleTxSource::core(test_db.db().clone()),
                db: test_db.db().clone(),
                _test_db: test_db,
                service,
                handle,
                household,
            }
        }

        fn db(&self) -> &stube_db::Db {
            &self.db
        }

        async fn begin(&self) -> HouseholdTx {
            self.tx_source
                .begin(&TxScope::for_job(self.household, SEARCH_INDEX_JOB))
                .await
                .unwrap()
        }

        async fn deliver_household_deleted(&self) -> Result<(), ErrorCode> {
            let subject = GlobalId::from_parts("core", "household", self.household.uuid()).unwrap();
            let event = EventEnvelope::new(
                EventId::new(),
                self.household,
                "identity",
                "dev.stube.core.household.deleted",
                subject,
                json!({}),
                at(),
            );
            let tx = self.db().instance_tx().await.unwrap();
            let mut delivery = DeliveryTx::instance(tx.into_transaction());
            let result = HouseholdDeleted(self.handle.clone())
                .handle(&mut delivery, &event)
                .await;
            delivery.into_instance().unwrap().commit().await.unwrap();
            result
        }

        async fn run_household_purge(&self) -> JobOutcome {
            let ctx = JobCtx::new(
                JobId::new(),
                SEARCH_HOUSEHOLD_PURGE_JOB,
                None,
                1,
                Arc::new(Control),
            );
            let payload = json!({ "household": self.household.uuid().to_string() }).to_string();
            HouseholdPurge(self.handle.clone()).run(ctx, payload).await
        }

        async fn purge_module(&self, module: &str) {
            let mut tx = self.begin().await;
            purge_module(&mut tx, module).await.unwrap();
            tx.commit().await.unwrap();
        }

        async fn counts(&self, table: &str) -> i64 {
            let mut tx = self.begin().await;
            let count = sqlx::query_scalar(AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
                .fetch_one(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            count
        }

        async fn jobs_of(&self, kind: &str) -> i64 {
            // Instance jobs are invisible under household row-level security.
            let mut tx = self.db().instance_tx().await.unwrap();
            let count = sqlx::query_scalar("SELECT count(*) FROM core.jobs WHERE kind = $1")
                .bind(kind)
                .fetch_one(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            count
        }

        /// One row in every table of the change.
        async fn insert_everything(&self) {
            let object = Uuid::now_v7();
            let mut tx = self.begin().await;
            let statements = [
                "INSERT INTO core.search_settings (household_id) VALUES ($1)",
                "INSERT INTO core.search_pending (household_id, object_id, kind, revision, op) \
                 VALUES ($1, $2, 'notes/note', 1, 'upsert')",
                "INSERT INTO core.search_tombstones (household_id, object_id, revision) \
                 VALUES ($1, $2, 1)",
                "INSERT INTO core.search_reindex_runs (id, household_id, generation, state, \
                 requested_by) VALUES (gen_random_uuid(), $1, 1, 'completed', gen_random_uuid())",
            ];
            for sql in statements {
                sqlx::query(sql)
                    .bind(self.household)
                    .bind(object)
                    .execute(tx.conn())
                    .await
                    .unwrap();
            }
            sqlx::query(
                "INSERT INTO core.search_documents (household_id, object_id, kind, revision, \
                 title, body, lang, created_at, updated_at, generation, tsv) \
                 VALUES ($1, $2, 'notes/note', 1, 't', 'b', 'simple', now(), now(), 1, ''::tsvector)",
            )
            .bind(self.household)
            .bind(object)
            .execute(tx.conn())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO core.search_embeddings (household_id, object_id, space, embedding) \
                 VALUES ($1, $2, 'clip-vit-b32', '[1,0]'::vector)",
            )
            .bind(self.household)
            .bind(object)
            .execute(tx.conn())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO core.activities (household_id, id, type, actor_kind, actor_id, \
                 object_kind, object_id, published) \
                 VALUES ($1, gen_random_uuid(), 'Create', 'core/account', gen_random_uuid(), \
                 'notes/note', $2, now())",
            )
            .bind(self.household)
            .bind(object)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        /// `rows` tombstones, plus one row of `kind` in every module table.
        async fn insert_module_rows(&self, kind: &str, rows: i32) {
            let mut tx = self.begin().await;
            sqlx::query(
                "INSERT INTO core.search_tombstones (household_id, object_id, revision, kind) \
                 SELECT $1, gen_random_uuid(), 1, $3 FROM generate_series(1, $2)",
            )
            .bind(self.household)
            .bind(rows)
            .bind(kind)
            .execute(tx.conn())
            .await
            .unwrap();
            let object = Uuid::now_v7();
            sqlx::query(
                "INSERT INTO core.search_documents (household_id, object_id, kind, revision, \
                 title, body, lang, created_at, updated_at, generation, tsv) \
                 VALUES ($1, $2, $3, 1, 't', 'b', 'simple', now(), now(), 1, ''::tsvector)",
            )
            .bind(self.household)
            .bind(object)
            .bind(kind)
            .execute(tx.conn())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO core.search_pending (household_id, object_id, kind, revision, op) \
                 VALUES ($1, $2, $3, 1, 'upsert')",
            )
            .bind(self.household)
            .bind(object)
            .bind(kind)
            .execute(tx.conn())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO core.activities (household_id, id, type, actor_kind, actor_id, \
                 object_kind, object_id, published) \
                 VALUES ($1, gen_random_uuid(), 'Create', 'core/account', gen_random_uuid(), \
                 $2, $3, now())",
            )
            .bind(self.household)
            .bind(kind)
            .bind(object)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }
    }

    #[tokio::test]
    async fn deleted_household_leaves_no_rows_even_if_household_jobs_cancelled() {
        let fixture = Fixture::new().await;
        fixture.insert_everything().await;
        let mut tx = fixture.begin().await;
        sqlx::query("UPDATE core.jobs SET state = 'cancelled' WHERE household_id = $1")
            .bind(fixture.household)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();

        fixture.deliver_household_deleted().await.unwrap();
        assert_eq!(fixture.run_household_purge().await, JobOutcome::Done);

        for table in HOUSEHOLD_TABLES {
            assert_eq!(fixture.counts(table).await, 0, "{table}");
        }
    }

    #[tokio::test]
    async fn household_purge_commits_in_batches_of_1000() {
        let fixture = Fixture::new().await;
        fixture.insert_module_rows("notes/note", 2_500).await;

        assert!(
            fixture
                .service
                .purge_household_batch(fixture.household)
                .await
                .unwrap()
        );
        assert_eq!(
            fixture.counts("core.search_tombstones").await,
            1_500,
            "one batch deletes 1,000 rows"
        );

        assert_eq!(fixture.run_household_purge().await, JobOutcome::Done);
        assert_eq!(fixture.counts("core.search_tombstones").await, 0);
    }

    #[tokio::test]
    async fn household_purge_enqueued_once_on_redelivery() {
        let fixture = Fixture::new().await;

        fixture.deliver_household_deleted().await.unwrap();
        fixture.deliver_household_deleted().await.unwrap();

        assert_eq!(fixture.jobs_of(SEARCH_HOUSEHOLD_PURGE_JOB).await, 1);
    }

    #[tokio::test]
    async fn interrupted_purge_resumes() {
        let fixture = Fixture::new().await;
        fixture.insert_module_rows("notes/note", 2_500).await;
        fixture
            .service
            .purge_household_batch(fixture.household)
            .await
            .unwrap();
        assert_eq!(fixture.counts("core.search_tombstones").await, 1_500);

        assert_eq!(fixture.run_household_purge().await, JobOutcome::Done);
        assert_eq!(fixture.counts("core.search_tombstones").await, 0);
    }

    #[tokio::test]
    async fn module_purge_removes_only_that_module() {
        let fixture = Fixture::new().await;
        fixture.insert_module_rows("notes/note", 1).await;
        fixture.insert_module_rows("photos/photo", 1).await;

        fixture.purge_module("notes").await;
        assert_eq!(fixture.counts("core.search_documents").await, 1);
        assert_eq!(fixture.counts("core.search_tombstones").await, 1);
        assert_eq!(fixture.counts("core.search_pending").await, 1);
        assert_eq!(fixture.counts("core.activities").await, 1);
        let mut tx = fixture.begin().await;
        let kind: String = sqlx::query_scalar("SELECT kind FROM core.search_documents")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        assert_eq!(kind, "photos/photo");
        tx.commit().await.unwrap();
    }

    /// What an earlier build queued may run after the module is on again.
    #[tokio::test]
    async fn a_left_over_module_purge_job_deletes_nothing() {
        let fixture = Fixture::new().await;
        fixture.insert_module_rows("notes/note", 1).await;
        let ctx = JobCtx::new(
            JobId::new(),
            SEARCH_MODULE_PURGE_JOB,
            Some(fixture.household),
            1,
            Arc::new(Control),
        );

        let outcome = ModulePurge
            .run(ctx, json!({ "module": "notes" }).to_string())
            .await;

        assert_eq!(outcome, JobOutcome::Done);
        assert_eq!(fixture.counts("core.search_documents").await, 1);
    }

    /// The index worker commits a document it claimed before the purge looked.
    #[tokio::test]
    async fn a_purge_waits_for_a_drain_and_removes_what_it_indexed() {
        let fixture = Fixture::new().await;
        let now = at();
        let document = IndexDocument::new(
            GlobalId::from_parts("notes", "note", Uuid::now_v7()).unwrap(),
            1,
            "title",
            "body",
            now,
            now,
        );
        let mut drain = fixture.begin().await;
        sqlx::query(
            "INSERT INTO core.search_pending (household_id, object_id, kind, revision, op, doc) \
             VALUES ($1, $2, 'notes/note', 1, 'upsert', $3)",
        )
        .bind(fixture.household)
        .bind(document.id.uuid())
        .bind(serde_json::to_value(StoredDocument::from(&document)).unwrap())
        .execute(drain.conn())
        .await
        .unwrap();
        drain.commit().await.unwrap();
        let mut drain = fixture.begin().await;
        let rows = claim(&mut drain, fixture.household, &[]).await.unwrap();
        for row in &rows {
            apply_row(&mut drain, row, 1, "simple").await.unwrap();
        }

        let purge = fixture.purge_module("notes");
        let commit = async {
            let mut conn = fixture.db().pool().acquire().await.unwrap();
            tokio::time::timeout(Duration::from_secs(8), async {
                while !sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS (SELECT 1 FROM pg_stat_activity \
                      WHERE datname = current_database() AND wait_event_type = 'Lock')",
                )
                .fetch_one(&mut *conn)
                .await
                .unwrap()
                {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            })
            .await
            .unwrap();
            drain.commit().await.unwrap();
        };
        tokio::join!(purge, commit);

        assert_eq!(rows.len(), 1);
        assert_eq!(fixture.counts("core.search_documents").await, 0);
        assert_eq!(fixture.counts("core.search_pending").await, 0);
    }
}
